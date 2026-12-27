// Test-only DXGI probe. See display_probe.md for build and usage.
// Emit QPC seconds, accumulated frames, changed pixels and visibility.
// The only readback is a small rectangle in the test-owned viewport.
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstdlib>
#include <vector>

using Microsoft::WRL::ComPtr;

#define CHECK(call) do { \
    const HRESULT result = (call); \
    if (FAILED(result)) { \
        fprintf(stderr, "Display probe: %s failed (0x%08lX)\n", #call, result); \
        return 1; \
    } \
} while (0)

static HRESULT find_primary(IDXGIFactory1* factory, ComPtr<IDXGIAdapter1>& adapter,
                            ComPtr<IDXGIOutput>& output) {
    for (UINT i = 0; ; ++i) {
        HRESULT hr = factory->EnumAdapters1(i, adapter.ReleaseAndGetAddressOf());
        if (FAILED(hr)) return hr;
        for (UINT j = 0; ; ++j) {
            hr = adapter->EnumOutputs(j, output.ReleaseAndGetAddressOf());
            if (hr == DXGI_ERROR_NOT_FOUND) break;
            if (FAILED(hr)) return hr;
            DXGI_OUTPUT_DESC desc{};
            hr = output->GetDesc(&desc);
            if (FAILED(hr)) return hr;
            if (desc.AttachedToDesktop && desc.DesktopCoordinates.left == 0 &&
                desc.DesktopCoordinates.top == 0) return S_OK;
        }
    }
}

static bool visible(HWND window, const RECT& initial, const D3D11_BOX& box) {
    RECT current{};
    if (!GetWindowRect(window, &current) || !EqualRect(&initial, &current)) return false;
    // Check nine points for other windows covering the sample.
    for (UINT x : {box.left, (box.left + box.right) / 2, box.right - 1}) {
        for (UINT y : {box.top, (box.top + box.bottom) / 2, box.bottom - 1}) {
            POINT pt{static_cast<LONG>(x), static_cast<LONG>(y)};
            if (GetAncestor(WindowFromPoint(pt), GA_ROOT) != window) return false;
        }
    }
    return true;
}

int main(int argc, char** argv) {
    if (argc != 3) return 2;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HWND window = reinterpret_cast<HWND>(_strtoui64(argv[1], nullptr, 10));
    const DWORD expected = strtoul(argv[2], nullptr, 10);
    DWORD pid = 0;
    if (!GetWindowThreadProcessId(window, &pid) || pid != expected) return 3;

    ComPtr<IDXGIFactory1> factory;
    CHECK(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    ComPtr<IDXGIAdapter1> adapter;
    ComPtr<IDXGIOutput> output;
    CHECK(find_primary(factory.Get(), adapter, output));
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    CHECK(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, 0, nullptr, 0,
                            D3D11_SDK_VERSION, &device, nullptr, &context));
    ComPtr<IDXGIOutput1> output1;
    CHECK(output.As(&output1));
    ComPtr<IDXGIOutputDuplication> duplication;
    CHECK(output1->DuplicateOutput(device.Get(), &duplication));
    DXGI_OUTDUPL_DESC desc{};
    duplication->GetDesc(&desc);
    const auto& mode = desc.ModeDesc;
    RECT rect{};
    constexpr UINT width = 256, height = 384;
    if (!GetWindowRect(window, &rect) || rect.left < 0 || rect.top < 0 ||
        rect.right > static_cast<LONG>(mode.Width) || rect.bottom > static_cast<LONG>(mode.Height) ||
        rect.right - rect.left < 320 || rect.bottom - rect.top < 400 ||
        desc.Rotation != DXGI_MODE_ROTATION_IDENTITY || !mode.RefreshRate.Denominator ||
        !mode.RefreshRate.Numerator) {
        fprintf(stderr, "Display probe needs an unrotated primary display with a known refresh rate and room for the test window.\n");
        return 4;
    }
    const UINT x = (rect.left + rect.right - width) / 2 - 24;
    const UINT y = (rect.top + rect.bottom - height) / 2;
    const D3D11_BOX box{x, y, 0, x + width, y + height, 1};
    D3D11_TEXTURE2D_DESC td{};
    td.Width = width;
    td.Height = height;
    td.MipLevels = td.ArraySize = td.SampleDesc.Count = 1;
    td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    td.Usage = D3D11_USAGE_STAGING;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> staging;
    CHECK(device->CreateTexture2D(&td, nullptr, &staging));
    std::vector<unsigned char> previous(width * height);
    LARGE_INTEGER frequency;
    QueryPerformanceFrequency(&frequency);
    printf("%u %u %u %u\n", mode.Width, mode.Height, mode.RefreshRate.Numerator, mode.RefreshRate.Denominator);
    fflush(stdout);

    const auto deadline = GetTickCount64() + 90000;
    while (GetWindowThreadProcessId(window, &pid) && pid == expected && GetTickCount64() < deadline) {
        DXGI_OUTDUPL_FRAME_INFO frame{};
        ComPtr<IDXGIResource> resource;
        HRESULT hr = duplication->AcquireNextFrame(100, &frame, &resource);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT) continue;
        CHECK(hr);
        if (!frame.LastPresentTime.QuadPart) { // Mouse pointer only
            CHECK(duplication->ReleaseFrame());
            continue;
        }
        const bool clear = visible(window, rect, box);
        unsigned changed = 0;
        if (clear) {
            ComPtr<ID3D11Texture2D> desktop;
            CHECK(resource.As(&desktop));
            context->CopySubresourceRegion(staging.Get(), 0, 0, 0, 0, desktop.Get(), 0, &box);
            D3D11_MAPPED_SUBRESOURCE map{};
            CHECK(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map));
            for (UINT j = 0; j < height; ++j) {
                const auto* row = static_cast<unsigned char*>(map.pData) + j * map.RowPitch;
                auto* last = previous.data() + j * width;
                for (UINT i = 0; i < width; ++i) {
                    const auto green = row[i * 4 + 1]; // BGRA
                    changed += abs(green - last[i]) >= 12;
                    last[i] = green;
                }
            }
            context->Unmap(staging.Get(), 0);
        }
        CHECK(duplication->ReleaseFrame());
        const double seconds = double(frame.LastPresentTime.QuadPart) / frequency.QuadPart;
        printf("%.9f %u %u %d\n", seconds, frame.AccumulatedFrames, changed, clear);
    }
}

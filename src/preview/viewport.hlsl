
Texture2D<float4> albedoTexture : register(t0);
Texture2D<float4> normalTexture : register(t1);
Texture2D<float4> specularTexture : register(t2);
Texture2D<float4> hdrTexture : register(t3);
SamplerState linearRepeat : register(s0);

struct Input {
    float3 position : POSITION;
    float2 uv : TEXCOORD0;
    float3 diffuse : TEXCOORD1;
    float3 highlight : TEXCOORD2;
    float3 edge : TEXCOORD3;
    float3 tint : TEXCOORD4;
    float3 normal : TEXCOORD5;
    float3 tangent : TEXCOORD6;
    float3 bitangent : TEXCOORD7;
    float3 key : TEXCOORD8;
    float3 light : TEXCOORD9;
    float3 material : TEXCOORD10;
    float3 scale : TEXCOORD11;
};

struct Fragment {
    float4 position : SV_POSITION;
    float2 uv : TEXCOORD0;
    float3 diffuse : TEXCOORD1;
    float3 highlight : TEXCOORD2;
    float3 edge : TEXCOORD3;
    float3 tint : TEXCOORD4;
    float3 normal : TEXCOORD5;
    linear float3 tangent : TEXCOORD6;
    linear float3 bitangent : TEXCOORD7;
    float3 key : TEXCOORD8;
    float3 light : TEXCOORD9;
    float3 material : TEXCOORD10;
    float3 scale : TEXCOORD11;
    float2 reverseLight : TEXCOORD12;
    float3 reverseDiffuse : TEXCOORD13;
    float3 reverseHighlight : TEXCOORD14;
    float4 posed : TEXCOORD15;
};

cbuffer Camera : register(b0) {
    float4 rowX, rowZ, rowY, inverseScale;
};

float3 rotateDirection(float3 v) {
    return (float3(dot(rowX.xyz,v),dot(rowZ.xyz,v),dot(rowY.xyz,v))*inverseScale.xyz).xzy;
}

float hdrFloat(int x, int y) {
    uint4 b = (uint4)round(hdrTexture.Load(int3(x, y, 0)) * 255.0);
    return asfloat(b.x | (b.y << 8) | (b.z << 16) | (b.w << 24));
}
float3 hdrVector(int x, int y) {
    return float3(hdrFloat(x, y), hdrFloat(x + 1, y), hdrFloat(x + 2, y));
}
float3 hdrIrradiance(float3 n) {
    float basis[9] = {0.282095, 0.488603*n.y, 0.488603*n.z, 0.488603*n.x,
        1.092548*n.x*n.y, 1.092548*n.y*n.z, 0.315392*(3.0*n.z*n.z-1.0),
        1.092548*n.x*n.z, 0.546274*(n.x*n.x-n.y*n.y)};
    float3 result = 0.0;
    [unroll] for (int i = 0; i < 9; ++i) result += hdrVector(i * 3, 0) * basis[i];
    return max(result, 0.0);
}
// Rows follow the SH coefficients, original radiance and three gloss levels.
float3 hdrSample(float2 uv, int originalWidth, int level) {
    int width = level == 3 ? originalWidth : min(originalWidth, 64);
    int height = width >> 1;
    int row = level == 3 ? 1 : 1 + (originalWidth >> 1) + level * height;
    float x = uv.x * width - 0.5;
    float y = clamp(uv.y * height - 0.5, 0.0, (float)(height - 1));
    int x0 = (int)floor(x);
    if (x0 < 0) x0 += width;
    int x1 = x0 + 1 == width ? 0 : x0 + 1;
    int y0 = (int)floor(y);
    int y1 = min(y0 + 1, height - 1);
    return lerp(lerp(hdrVector(3*x0, y0+row), hdrVector(3*x1, y0+row), frac(x)),
        lerp(hdrVector(3*x0, y1+row), hdrVector(3*x1, y1+row), frac(x)), frac(y));
}
float3 hdrCompress(float3 radiance) {
    return radiance / (1.0 + dot(radiance, float3(0.2126, 0.7152, 0.0722)) * 0.5);
}

void hdrLight(float3 n, float3 camera, float2 dimensions, float2 shine,
              out float3 diffuse, out float3 highlight) {
    float3 irradiance = hdrIrradiance(n);
    diffuse = sqrt(hdrCompress(irradiance));
    highlight = 0.0;
    if (shine.x > 0.0) {
        float3 reflected = n * (2.0 * dot(n, -camera)) + camera;
        float falloff = max(shine.y, 1.0);
        float gloss = falloff / (falloff + 24.0);
        float2 uv = float2(atan2(reflected.y, reflected.x) / 6.28318530718 + 0.5,
                           acos(clamp(reflected.z, -1.0, 1.0)) / 3.14159265359);
        int width = (int)round(dimensions.x);
        float lod = clamp(0.5 * log2(falloff) - 1.0, 0.0, 3.0);
        float3 filtered = hdrSample(uv, width, (int)lod);
        if (frac(lod) > 0.0)
            filtered = lerp(filtered, hdrSample(uv, width, (int)lod + 1), frac(lod));
        float3 radiance = lerp(irradiance, filtered, gloss);
        highlight = 255.0 * shine.x * hdrCompress(radiance);
    }
}

Fragment vertex(Input input) {
    Fragment output;
    uint flags = (uint)round(input.light.z);
    output.reverseDiffuse = 0.0;
    output.reverseHighlight = 0.0;
    output.posed = 0.0;
    if (inverseScale.x != 0.0) {
        float4 p = float4(input.position, 1.0);
        input.position = float3(dot(rowX,p),dot(rowZ,p),dot(rowY,p));
        if ((flags & 80) != 0) {
            // HDR directions are world-space. Only the camera axis moves.
            input.key = rowY.xyz * inverseScale.z;
        } else {
        input.normal = rotateDirection(input.normal);
        input.tangent = rotateDirection(input.tangent);
        input.bitangent = rotateDirection(input.bitangent);
        }
    }
    output.reverseLight = 0.0;
    // Keep the farthest representable scene depth below the clear value of 1.
    output.position = float4(input.position.xy, input.position.z * 0.99999994, 1.0);
    output.uv = input.uv;
    output.diffuse = input.diffuse;
    output.highlight = input.highlight;
    // Matte surfaces need only diffuse vertex lighting.
    if (((uint)round(input.light.z) & 32) != 0) {
        output.diffuse = input.light.x + input.light.y * max(dot(input.normal, input.key), 0.0);
        output.highlight = 0.0;
        output.reverseLight.x = input.light.x + input.light.y * max(dot(-input.normal, input.key), 0.0);
    }
    // Diagnostic faces already carry a solid colour. Clay and normals must
    // not replace it during an orbit, including on back-facing triangles.
    uint inspection = (flags & 1024) != 0 ? 0 : ((uint)inverseScale.w & 3);
    if ((flags & 64) != 0) {
        hdrLight(input.normal, input.key, input.light.xy, input.material.yz, output.diffuse, output.highlight);
        hdrLight(-input.normal, input.key, input.light.xy, input.material.yz, output.reverseDiffuse, output.reverseHighlight);
        if (inspection == 1) {
            output.highlight = 205.0 * output.diffuse;
            output.reverseHighlight = 205.0 * output.reverseDiffuse;
            output.diffuse = output.reverseDiffuse = 0.0;
        }
    } else if (inspection == 1) {
        output.diffuse = 0.0;
        output.highlight = 205.0 * (input.light.x + input.light.y * max(dot(input.normal,input.key),0.0));
        output.reverseLight.y = 205.0 * (input.light.x + input.light.y * max(dot(-input.normal,input.key),0.0));
    } else if (inspection == 2) {
        output.diffuse = 0.0;
        output.highlight = (input.normal + 1.0) * 127.5;
    }
    output.edge = input.edge;
    output.tint = input.tint;
    output.normal = input.normal;
    output.tangent = input.tangent;
    output.bitangent = input.bitangent;
    output.key = input.key;
    output.light = input.light;
    output.material = input.material;
    output.scale = input.scale;
    return output;
}

cbuffer Palette : register(b1) {
    float4 joints[(4096 / 6) * 6];
};
Fragment skinned(Input input, uint4 skin : BLENDINDICES) {
    float3 p = 0, n = 0, tangent = 0, bitangent = 0;
    bool authored = ((uint)round(input.light.z) & 2048) != 0 && skin.w == 0;
    float total = 0;
    [unroll] for (uint i = 0; i < 4; ++i) {
        float w = (skin.z >> (8*i)) & 255;
        if (w > 0) {
            uint j = ((skin[i / 2] >> (16*(i % 2))) & 65535) * 6;
            float4 v = float4(input.position,1);
            p += w * float3(dot(joints[j],v),dot(joints[j+1],v),dot(joints[j+2],v));
            n += w * float3(dot(joints[j+3].xyz,input.normal),
                dot(joints[j+4].xyz,input.normal),dot(joints[j+5].xyz,input.normal));
            if (authored) {
                float3x3 linearPart = float3x3(joints[j].xyz, joints[j+1].xyz, joints[j+2].xyz);
                tangent += w * mul(linearPart, input.tangent);
                bitangent += w * mul(linearPart, input.bitangent);
            }
            total += w;
        }
    }
    if (total > 0) {
        input.position = p / total;
        if (authored) {
            input.tangent = tangent / total;
            input.bitangent = bitangent / total;
        }
        if (dot(n,n) > 0) input.normal = normalize(n);
    }
    if (skin.w != 0) {
        uint offset = (skin.w - 1) * 6;
        float3 uv = float3(input.uv, 1);
        input.uv = float2(dot(joints[offset].xyz, uv), dot(joints[offset+1].xyz, uv));
    }
    Fragment result = vertex(input);
    result.posed = float4(input.position, authored ? 0.0 : 1.0);
    return result;
}

// GPUI consumes BGRA. Keep standard RGBA for exports and CPU overlays.
float4 outputColor(float4 rgba) {
    return ((uint)inverseScale.w & 8) != 0 ? rgba.bgra : rgba;
}

// Invisible texels may contain arbitrary RGB. Exclude them from the colour
// filter without changing the nearest-texel silhouette used by picking.
float4 cutoutTap(uint2 p) {
    float4 tap = albedoTexture.Load(int3(p, 0));
    return tap.a * 255.0 >= 31.5 ? float4(tap.rgb, 1.0) : 0.0;
}

// frac keeps coordinates within a single repeat, including a possible
// rounded endpoint. For 0 <= p < 2*size one subtraction replaces uint modulo.
uint2 wrapOnce(uint2 p, uint2 size) {
    return (p >= size) ? p - size : p;
}

float4 pixel(Fragment input, bool clockwise : SV_IsFrontFace) : SV_TARGET {
    uint aw, ah;
    albedoTexture.GetDimensions(aw, ah);
    uint2 size = uint2(aw, ah);
    float2 texelPosition = frac(input.uv) * size;
    float4 exact = albedoTexture.Load(int3(wrapOnce(uint2(texelPosition), size), 0)) * 255.0;
    float4 texel = albedoTexture.Sample(linearRepeat, input.uv) * 255.0;
    uint maps = (uint)round(input.light.z);
    if ((maps & 8) != 0) {
        return outputColor(float4(floor(exact.rgb * input.tint + 0.5), exact.a) / 255.0);
    }
    float3 edge = input.edge;
    if (((uint)inverseScale.w & 4) != 0) {
        // Each barycentric weight is zero on its opposite edge. Dividing
        // by the gradient magnitude gives the perpendicular distance in pixels.
        float3 dx = ddx(edge), dy = ddy(edge);
        edge *= rsqrt(max(dx*dx + dy*dy, 1e-20));
    }
    // Reconstruct the triangle frame for missing tangents or moving UVs.
    // Authored frames already followed the weighted joints in the vertex shader.
    if (input.posed.w > 0.5 && (maps & 1) != 0) {
        float3 a = ddx(input.posed.xyz), b = ddy(input.posed.xyz);
        float2 u = ddx(input.uv), v = ddy(input.uv);
        float handedness = sign(u.x*v.y - u.y*v.x);
        float3 t = (a*v.y - b*u.y)*handedness;
        float3 bt = (b*u.x - a*v.x)*handedness;
        if (dot(t,t) > 0 && dot(bt,bt) > 0) {
            t = normalize(t);
            bt = normalize(bt);
            input.tangent = (maps & 16) != 0 ? t : rotateDirection(t);
            input.bitangent = (maps & 16) != 0 ? bt : rotateDirection(bt);
        }
    }
    // A discarded neighbour cannot supply reliable derivatives afterwards.
    float2 uvDx = ddx(input.uv), uvDy = ddy(input.uv);
    // Preserve exact coverage at cutout borders, including wrapped UVs.
    clip(exact.a - 31.5);
    [branch] if (texel.a < 254.999) {
        float2 pos = texelPosition - 0.5;
        uint2 lo = wrapOnce(uint2(int2(floor(pos)) + int2(size)), size);
        uint2 hi = wrapOnce(lo + 1, size);
        float2 f = frac(pos);
        float4 sum = lerp(lerp(cutoutTap(lo), cutoutTap(uint2(hi.x, lo.y)), f.x),
                          lerp(cutoutTap(uint2(lo.x, hi.y)), cutoutTap(hi), f.x), f.y);
        texel.rgb = sum.rgb * (255.0 / max(sum.a, 1e-6));
    }
    float3 diffuse = input.diffuse;
    float3 highlight = input.highlight;
    // Positive screen-space area means the normal points away from the camera.
    if (inverseScale.x != 0.0 && clockwise && (maps & 1024) == 0) {
        input.normal = -input.normal;
        if ((maps & 64) != 0) {
            diffuse = input.reverseDiffuse;
            highlight = input.reverseHighlight;
        } else if (((uint)inverseScale.w & 3) == 1) {
            highlight = input.reverseLight.yyy;
        } else if ((maps & 32) != 0) {
            diffuse = input.reverseLight.xxx;
            highlight = input.reverseLight.yyy;
        }
    }
    // Per-pixel HDR (16) or directional (128), including untextured gloss.
    if ((maps & 144) != 0 && dot(input.normal, input.normal) > 0.0) {
        float3 n = normalize(input.normal);
        if ((maps & 1) != 0) {
            float2 xy = normalTexture.SampleGrad(linearRepeat, input.uv, uvDx, uvDy).rg * 2.0 - 1.0;
            float z = sqrt(saturate(1.0 - dot(xy, xy)));
            // Orthogonalise after interpolation. The interpolated bitangent
            // preserves the sign of authored tangents across mirrored UVs.
            float3 t = input.tangent - n * dot(n, input.tangent);
            if (dot(t, t) > 0.0) {
                t = normalize(t);
                float3 b = cross(n, t);
                float signB = dot(b, input.bitangent) < 0.0 ? -1.0 : 1.0;
                float3 perturbed = (t * xy.x + b * xy.y * signB) * input.material.x + n * z;
                if (dot(perturbed, perturbed) > 0.0) n = normalize(perturbed);
            }
        }
        float2 shine = input.material.yz;
        if ((maps & 2) != 0) {
            float4 mask = specularTexture.SampleGrad(linearRepeat, input.uv, uvDx, uvDy);
            if ((maps & 768) != 0) {
                float region = saturate((mask.b - 0.55) * 4.0)
                             * saturate((mask.r - mask.g - 0.2) * 5.0);
                shine.x *= lerp(1.0, (maps & 512) != 0 ? 0.0 : 0.22, region);
            }
            mask.rg *= mask.rg;
            shine *= float2(dot(mask.rgb, input.scale), mask.a);
        }
        if ((maps & 16) != 0) {
            hdrLight(n, input.key, input.light.xy, shine, diffuse, highlight);
        } else {
            float3 halfway = normalize(input.key - float3(0.0, 1.0, 0.0));
            float facing = max(dot(n, input.key), 0.0);
            diffuse = input.light.x + input.light.y * facing;
            highlight = 255.0 * shine.x * saturate(facing * 8.0) * pow(saturate(dot(n, halfway)), max(shine.y, 1.0));
        }
    }
    float3 lit = floor(clamp(round(texel.rgb) * diffuse + highlight, 0.0, 255.0));
    float3 color = floor(clamp(lit * input.tint + 0.5, 0.0, 255.0));
    if ((maps & 4) != 0) {
        float2 cell = floor(input.uv * 16.0);
        bool odd = frac((cell.x + cell.y) * 0.5) != 0.0;
        color = odd ? float3(210.0, 225.0, 240.0) : float3(45.0, 65.0, 84.0);
    }
    // Preprojected frames already carry pixel distances. Solid triangles use (1,1,1).
    if (((uint)inverseScale.w & 4) != 0 || any(input.edge != 1.0)) {
        float coverage = 1.0 - smoothstep(0.12, 1.12, min(edge.x, min(edge.y, edge.z)));
        color = lerp(color, float3(35.0, 210.0, 240.0), coverage * 0.88);
    }
    return outputColor(float4(color / 255.0, 1.0));
}

// The overlay pass reuses the camera constant buffer after mesh drawing.
float4 line_vs(uint i : SV_VertexID) : SV_POSITION {
    float2 p = floor(lerp(rowX.xy, rowX.zw, (float)i / max(1.0, rowZ.z))) + 0.5;
    return float4(p * rowZ.xy + float2(-1, 1), rowZ.w, 1);
}
float4 line_ps() : SV_TARGET { return rowY; }

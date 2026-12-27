#[cfg(windows)]
#[path = "src/preview/shader_compiler.rs"]
mod shader_compiler;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(embedded_viewport_shaders)");
    println!("cargo:rerun-if-changed=src/preview/viewport.hlsl");
    println!("cargo:rerun-if-changed=src/preview/shader_compiler.rs");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use windows::core::s;
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        for (name, entry, profile) in [
            ("line_vs", s!("line_vs"), s!("vs_5_0")),
            ("line_ps", s!("line_ps"), s!("ps_5_0")),
            ("vertex", s!("vertex"), s!("vs_5_0")),
            ("pixel", s!("pixel"), s!("ps_5_0")),
            ("skinned", s!("skinned"), s!("vs_5_0")),
        ] {
            let compiled = shader_compiler::shader(entry, profile)
                .unwrap_or_else(|e| panic!("Failed to compile {name} shader: {e:#}"));
            std::fs::write(
                out.join(format!("{name}.cso")),
                shader_compiler::blob_bytes(&compiled),
            )
            .unwrap();
        }
        println!("cargo:rustc-cfg=embedded_viewport_shaders");
    }
}

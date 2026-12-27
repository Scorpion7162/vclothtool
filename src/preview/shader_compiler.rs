use anyhow::{Context, Result};
use std::slice;
use windows::{
    Win32::Graphics::Direct3D::{Fxc::D3DCompile, ID3DBlob, ID3DInclude},
    core::{PCSTR, s},
};

const SHADER: &str = include_str!("viewport.hlsl");

pub fn shader(entry: PCSTR, profile: PCSTR) -> Result<ID3DBlob> {
    let mut bytecode = None;
    let mut errors = None;
    // D3DCompile reads the static shader source and fills the two COM outputs.
    let result = unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("vclothtool"),
            None,
            None::<&ID3DInclude>,
            entry,
            profile,
            0,
            0,
            &mut bytecode,
            Some(&mut errors),
        )
    };
    if let Err(error) = result {
        if let Some(errors) = errors.as_ref() {
            return Err(error).context(
                String::from_utf8_lossy(blob_bytes(errors))
                    .trim_end_matches('\0')
                    .to_owned(),
            );
        }
        return Err(error).context("Compiling viewport shader");
    }
    bytecode.context("Shader compiler returned no bytecode")
}

pub fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // The byte range is valid for the lifetime of the blob and is never mutated.
    unsafe { slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

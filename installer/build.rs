use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::write::ZlibEncoder;
use flate2::Compression;

fn write_res_entry(out: &mut Vec<u8>, res_type: u16, res_name: u16, data: &[u8], mem_flags: u16) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&mem_flags.to_le_bytes());
    out.extend_from_slice(&0x0409u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn compile_ico_to_res(ico_path: &Path, res_path: &Path) {
    let ico = fs::read(ico_path).expect("Failed to read setup .ico file");
    assert!(ico.len() >= 6, "Invalid .ico header");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;

    let mut res = Vec::new();
    write_res_entry(&mut res, 0, 0, &[], 0);

    let mut grp = Vec::with_capacity(6 + count * 14);
    grp.extend_from_slice(&0u16.to_le_bytes());
    grp.extend_from_slice(&1u16.to_le_bytes());
    grp.extend_from_slice(&(count as u16).to_le_bytes());

    for i in 0..count {
        let base = 6 + i * 16;
        let width = ico[base];
        let height = ico[base + 1];
        let color_count = ico[base + 2];
        let reserved = ico[base + 3];
        let planes = u16::from_le_bytes([ico[base + 4], ico[base + 5]]);
        let bit_count = u16::from_le_bytes([ico[base + 6], ico[base + 7]]);
        let bytes_in_res = u32::from_le_bytes([
            ico[base + 8],
            ico[base + 9],
            ico[base + 10],
            ico[base + 11],
        ]);
        let offset = u32::from_le_bytes([
            ico[base + 12],
            ico[base + 13],
            ico[base + 14],
            ico[base + 15],
        ]) as usize;

        let icon_id = (i + 1) as u16;
        let img = &ico[offset..offset + bytes_in_res as usize];
        write_res_entry(&mut res, 3 /* RT_ICON */, icon_id, img, 0x1010);

        grp.push(width);
        grp.push(height);
        grp.push(color_count);
        grp.push(reserved);
        grp.extend_from_slice(&planes.to_le_bytes());
        grp.extend_from_slice(&bit_count.to_le_bytes());
        grp.extend_from_slice(&bytes_in_res.to_le_bytes());
        grp.extend_from_slice(&icon_id.to_le_bytes());
    }

    write_res_entry(&mut res, 14 /* RT_GROUP_ICON */, 1, &grp, 0x1030);

    // Embed standard Windows asInvoker manifest (no UAC elevation required)
    const MANIFEST: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.1.4.0" processorArchitecture="amd64" name="WinIsland.Setup" type="win32"/>
  <description>WinIsland Native Installer</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#;
    write_res_entry(&mut res, 24 /* RT_MANIFEST */, 1, MANIFEST, 0x1030);

    fs::write(res_path, res).expect("Failed to write setup .res file");
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root_dir = manifest_dir.parent().unwrap();
    let src_exe = root_dir.join("target").join("release").join("win-island.exe");
    let ico_path = root_dir.join("assets").join("win-island-setup.ico");

    println!("cargo:rerun-if-changed={}", src_exe.display());
    println!("cargo:rerun-if-changed={}", ico_path.display());

    let raw = fs::read(&src_exe).unwrap_or_else(|e| {
        panic!(
            "Could not read {} (build win-island release first): {e}",
            src_exe.display()
        )
    });

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dst = out_dir.join("win-island.exe.zlib");
    let mut file = File::create(&dst).expect("Failed to create compressed payload");
    let mut encoder = ZlibEncoder::new(&mut file, Compression::best());
    encoder.write_all(&raw).expect("Failed to compress payload");
    encoder.finish().expect("Failed to finish compression");

    let res_path = out_dir.join("setup_icon.res");
    compile_ico_to_res(&ico_path, &res_path);
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

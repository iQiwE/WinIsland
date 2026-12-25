use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn write_res_entry(out: &mut Vec<u8>, res_type: u16, res_name: u16, data: &[u8], mem_flags: u16) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes()); // TYPE
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_name.to_le_bytes()); // NAME
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&mem_flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&0x0409u16.to_le_bytes()); // LanguageId (en-US)
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn compile_ico_to_res(ico_path: &Path, res_path: &Path) {
    let ico = fs::read(ico_path).expect("Failed to read .ico file");
    assert!(ico.len() >= 6, "Invalid .ico header");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;

    let mut res = Vec::new();
    // Обязательный пустой заголовок Win32 .res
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
    fs::write(res_path, res).expect("Failed to write .res file");
}

fn main() {
    slint_build::compile("ui/island.slint").expect("Failed to compile Slint UI");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("assets").join("win-island.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_path = out_dir.join("app_icon.res");
    compile_ico_to_res(&ico_path, &res_path);
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

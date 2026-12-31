// Quake WAD2 (`gfx.wad`) and LMP picture / palette / colormap loader (wad.c, draw.c).

use crate::pak::PakFilesystem;
use crate::qmath::{ascii_lower_byte, cstr_from_fixed, read_u32_le};

pub const TYP_PALETTE: u8 = 64;
pub const TYP_QTEX: u8 = 65;
pub const TYP_QPIC: u8 = 66;
pub const TYP_SOUND: u8 = 67;
pub const TYP_MIPTEX: u8 = 68;

pub enum WadError {
    TOO_SMALL,
    BAD_MAGIC,
    BAD_DIRECTORY,
    BAD_LUMP,
}

pub struct WadLump {
    pub name: String,
    pub offset: usize,
    pub disksize: usize,
    pub size: usize,
    pub lump_type: u8,
    pub compression: u8,
}

pub struct Wad2 {
    pub data: Vec<u8>,
    pub lumps: Vec<WadLump>,
}

fn clean_wad_name(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::new();
    let mut i: usize = 0;
    while i < bytes.len() && i < 16 {
        let b = bytes[i];
        if b == 0 {
            break;
        }
        out.push(ascii_lower_byte(b) as char);
        i = i + 1;
    }
    out
}

impl Wad2 {
    pub fn parse(data: Vec<u8>) -> Result<Wad2, WadError> {
        if data.len() < 12 {
            return Err(WadError::TOO_SMALL);
        }
        if data[0] != b'W' || data[1] != b'A' || data[2] != b'D' || data[3] != b'2' {
            return Err(WadError::BAD_MAGIC);
        }
        let numlumps = match read_u32_le(&data, 4) {
            Some(v) => v as usize,
            None => return Err(WadError::BAD_DIRECTORY),
        };
        let table_ofs = match read_u32_le(&data, 8) {
            Some(v) => v as usize,
            None => return Err(WadError::BAD_DIRECTORY),
        };
        let table_bytes = match numlumps.checked_mul(32) {
            Some(v) => v,
            None => return Err(WadError::BAD_DIRECTORY),
        };
        if table_ofs > data.len() || table_bytes > data.len() - table_ofs {
            return Err(WadError::BAD_DIRECTORY);
        }
        let mut lumps: Vec<WadLump> = Vec::new();
        let mut i: usize = 0;
        while i < numlumps {
            let base = table_ofs + i * 32;
            let filepos = match read_u32_le(&data, base) {
                Some(v) => v as usize,
                None => return Err(WadError::BAD_LUMP),
            };
            let disksize = match read_u32_le(&data, base + 4) {
                Some(v) => v as usize,
                None => return Err(WadError::BAD_LUMP),
            };
            let size = match read_u32_le(&data, base + 8) {
                Some(v) => v as usize,
                None => return Err(WadError::BAD_LUMP),
            };
            let lump_type = data[base + 12];
            let compression = data[base + 13];
            let raw_name = cstr_from_fixed(&data[base + 16..base + 32]);
            let name = clean_wad_name(&raw_name);
            if filepos > data.len() || disksize > data.len() - filepos {
                return Err(WadError::BAD_LUMP);
            }
            lumps.push(WadLump {
                name: name,
                offset: filepos,
                disksize: disksize,
                size: size,
                lump_type: lump_type,
                compression: compression,
            });
            i = i + 1;
        }
        Ok(Wad2 {
            data: data,
            lumps: lumps,
        })
    }

    pub fn find_lump(&self, name: &str) -> Option<&[u8]> {
        let want = clean_wad_name(name);
        let mut i: usize = 0;
        while i < self.lumps.len() {
            if self.lumps[i].name == want {
                let start = self.lumps[i].offset;
                let end = start + self.lumps[i].disksize;
                return Some(&self.data[start..end]);
            }
            i = i + 1;
        }
        None
    }

    pub fn find_pic(&self, name: &str) -> Option<QPic> {
        let bytes = self.find_lump(name)?;
        QPic::parse(bytes)
    }
}

pub struct QPic {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl QPic {
    pub fn parse(bytes: &[u8]) -> Option<QPic> {
        if bytes.len() < 8 {
            return None;
        }
        let width = read_u32_le(bytes, 0)?;
        let height = read_u32_le(bytes, 4)?;
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return None;
        }
        let expected = (width as usize).checked_mul(height as usize)?;
        if bytes.len() < 8 + expected {
            return None;
        }
        let mut pixels: Vec<u8> = Vec::new();
        pixels.extend_from_slice(&bytes[8..8 + expected]);
        Some(QPic {
            width: width,
            height: height,
            pixels: pixels,
        })
    }

    pub fn clone_pic(&self) -> QPic {
        QPic {
            width: self.width,
            height: self.height,
            pixels: self.pixels.clone(),
        }
    }
}

pub struct NamedPic {
    pub name: String,
    pub pic: QPic,
}

pub struct GfxCache {
    pub wad: Option<Wad2>,
    pub conchars: Vec<u8>,
    pub conback: Option<QPic>,
    pub pics: Vec<NamedPic>,
}

impl GfxCache {
    pub fn new() -> GfxCache {
        GfxCache {
            wad: None,
            conchars: Vec::new(),
            conback: None,
            pics: Vec::new(),
        }
    }

    pub fn load_from_pak(&mut self, pak: &PakFilesystem) {
        self.wad = None;
        self.conchars.clear();
        self.conback = None;
        self.pics.clear();

        if let Some(wad_bytes) = pak.find_file("gfx.wad") {
            let mut owned: Vec<u8> = Vec::new();
            owned.extend_from_slice(wad_bytes);
            if let Ok(wad) = Wad2::parse(owned) {
                if let Some(cc) = wad.find_lump("conchars") {
                    if cc.len() >= 128 * 128 {
                        self.conchars.extend_from_slice(&cc[..128 * 128]);
                    }
                }
                self.wad = Some(wad);
            }
        }
        if let Some(cb_bytes) = pak.find_file("gfx/conback.lmp") {
            self.conback = QPic::parse(cb_bytes);
        }
    }

    pub fn get_wad_pic(&mut self, name: &str) -> Option<&QPic> {
        let want = clean_wad_name(name);
        let mut i: usize = 0;
        while i < self.pics.len() {
            if self.pics[i].name == want {
                return Some(&self.pics[i].pic);
            }
            i = i + 1;
        }
        let parsed = match &self.wad {
            Some(w) => w.find_pic(&want),
            None => None,
        };
        match parsed {
            Some(pic) => {
                self.pics.push(NamedPic {
                    name: want,
                    pic: pic,
                });
                let idx = self.pics.len() - 1;
                Some(&self.pics[idx].pic)
            }
            None => None,
        }
    }

    pub fn load_pak_pic(&mut self, pak: &PakFilesystem, path: &str) -> Option<&QPic> {
        let mut i: usize = 0;
        while i < self.pics.len() {
            if self.pics[i].name == path {
                return Some(&self.pics[i].pic);
            }
            i = i + 1;
        }
        let bytes = pak.find_file(path)?;
        let pic = QPic::parse(bytes)?;
        self.pics.push(NamedPic {
            name: String::from(path),
            pic: pic,
        });
        let idx = self.pics.len() - 1;
        Some(&self.pics[idx].pic)
    }
}

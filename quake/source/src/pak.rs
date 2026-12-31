// Quake PACK archive reader and layered virtual filesystem (common.c).
//
// Reads player-supplied PAK0.PAK (and optional PAK1.PAK) in place with zero
// extraction. Later-mounted PAK files override earlier PAK files, matching
// Quake's COM_AddGameDirectory search order.

use crate::qmath::{cstr_from_fixed, normalize_qpath, read_u32_le};

pub const PAK_ENTRY_SIZE: usize = 64;
pub const PAK_NAME_LEN: usize = 56;

pub enum PakError {
    TOO_SMALL,
    BAD_MAGIC,
    BAD_DIRECTORY,
    BAD_ENTRY,
}

pub struct PakEntry {
    pub name: String,
    pub offset: usize,
    pub size: usize,
}

pub struct PakArchive {
    pub data: Vec<u8>,
    pub entries: Vec<PakEntry>,
}

impl PakArchive {
    pub fn parse(data: Vec<u8>) -> Result<PakArchive, PakError> {
        if data.len() < 12 {
            return Err(PakError::TOO_SMALL);
        }
        if data[0] != b'P' || data[1] != b'A' || data[2] != b'C' || data[3] != b'K' {
            return Err(PakError::BAD_MAGIC);
        }
        let dir_ofs = match read_u32_le(&data, 4) {
            Some(v) => v as usize,
            None => return Err(PakError::BAD_DIRECTORY),
        };
        let dir_len = match read_u32_le(&data, 8) {
            Some(v) => v as usize,
            None => return Err(PakError::BAD_DIRECTORY),
        };
        if dir_len % PAK_ENTRY_SIZE != 0 {
            return Err(PakError::BAD_DIRECTORY);
        }
        if dir_ofs > data.len() || dir_len > data.len() - dir_ofs {
            return Err(PakError::BAD_DIRECTORY);
        }
        let count = dir_len / PAK_ENTRY_SIZE;
        let mut entries: Vec<PakEntry> = Vec::new();
        let mut i: usize = 0;
        while i < count {
            let base = dir_ofs + i * PAK_ENTRY_SIZE;
            let raw_name = cstr_from_fixed(&data[base..base + PAK_NAME_LEN]);
            let norm = normalize_qpath(&raw_name);
            let file_ofs = match read_u32_le(&data, base + 56) {
                Some(v) => v as usize,
                None => return Err(PakError::BAD_ENTRY),
            };
            let file_len = match read_u32_le(&data, base + 60) {
                Some(v) => v as usize,
                None => return Err(PakError::BAD_ENTRY),
            };
            if file_ofs > data.len() || file_len > data.len() - file_ofs {
                return Err(PakError::BAD_ENTRY);
            }
            entries.push(PakEntry {
                name: norm,
                offset: file_ofs,
                size: file_len,
            });
            i = i + 1;
        }
        Ok(PakArchive {
            data: data,
            entries: entries,
        })
    }

    pub fn find_entry(&self, norm_name: &str) -> Option<&[u8]> {
        let mut i: usize = 0;
        while i < self.entries.len() {
            if self.entries[i].name == norm_name {
                let start = self.entries[i].offset;
                let end = start + self.entries[i].size;
                return Some(&self.data[start..end]);
            }
            i = i + 1;
        }
        None
    }
}

pub struct PakFilesystem {
    pub packs: Vec<PakArchive>,
}

impl PakFilesystem {
    pub fn new() -> PakFilesystem {
        PakFilesystem { packs: Vec::new() }
    }

    pub fn mount_pak(&mut self, data: Vec<u8>) -> Result<usize, PakError> {
        let pak = PakArchive::parse(data)?;
        let count = pak.entries.len();
        self.packs.push(pak);
        Ok(count)
    }

    // Search mounted PAKs from newest to oldest (PAK1 overrides PAK0).
    pub fn find_file(&self, path: &str) -> Option<&[u8]> {
        let norm = normalize_qpath(path);
        let mut p = self.packs.len();
        while p > 0 {
            p = p - 1;
            if let Some(slice) = self.packs[p].find_entry(&norm) {
                return Some(slice);
            }
        }
        None
    }

    pub fn has_file(&self, path: &str) -> bool {
        self.find_file(path).is_some()
    }

    // Authentic Quake registered-version check (presence of gfx/pop.lmp).
    pub fn is_registered(&self) -> bool {
        self.has_file("gfx/pop.lmp")
    }

    pub fn total_entries(&self) -> usize {
        let mut sum: usize = 0;
        let mut p: usize = 0;
        while p < self.packs.len() {
            sum = sum + self.packs[p].entries.len();
            p = p + 1;
        }
        sum
    }

    pub fn list_with_prefix(&self, prefix: &str) -> Vec<String> {
        let norm_prefix = normalize_qpath(prefix);
        let mut out: Vec<String> = Vec::new();
        let mut p: usize = 0;
        while p < self.packs.len() {
            let mut i: usize = 0;
            while i < self.packs[p].entries.len() {
                let name = &self.packs[p].entries[i].name;
                if name.starts_with(norm_prefix.as_str()) {
                    let mut dup = false;
                    let mut k: usize = 0;
                    while k < out.len() {
                        if out[k] == *name {
                            dup = true;
                            break;
                        }
                        k = k + 1;
                    }
                    if !dup {
                        out.push(name.clone());
                    }
                }
                i = i + 1;
            }
            p = p + 1;
        }
        out
    }
}

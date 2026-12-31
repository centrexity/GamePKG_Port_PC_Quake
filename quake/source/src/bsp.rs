// Quake BSP v29 loader, PVS RLE decompression, lightmap extents, and hull builders
// (bspfile.h, model.c).

use crate::qmath::{
    ascii_lower_byte, cstr_from_fixed, read_f32_le, read_i16_le, read_i32_le, read_u16_le,
    read_u32_le, Plane,
};

pub const BSP_VERSION: i32 = 29;
pub const HEADER_LUMPS: usize = 15;
pub const MAX_MAP_HULLS: usize = 4;

pub const LUMP_ENTITIES: usize = 0;
pub const LUMP_PLANES: usize = 1;
pub const LUMP_TEXTURES: usize = 2;
pub const LUMP_VERTEXES: usize = 3;
pub const LUMP_VISIBILITY: usize = 4;
pub const LUMP_NODES: usize = 5;
pub const LUMP_TEXINFO: usize = 6;
pub const LUMP_FACES: usize = 7;
pub const LUMP_LIGHTING: usize = 8;
pub const LUMP_CLIPNODES: usize = 9;
pub const LUMP_LEAFS: usize = 10;
pub const LUMP_MARKSURFACES: usize = 11;
pub const LUMP_EDGES: usize = 12;
pub const LUMP_SURFEDGES: usize = 13;
pub const LUMP_MODELS: usize = 14;

pub const CONTENTS_EMPTY: i32 = -1;
pub const CONTENTS_SOLID: i32 = -2;
pub const CONTENTS_WATER: i32 = -3;
pub const CONTENTS_SLIME: i32 = -4;
pub const CONTENTS_LAVA: i32 = -5;
pub const CONTENTS_SKY: i32 = -6;
pub const CONTENTS_ORIGIN: i32 = -7;
pub const CONTENTS_CLIP: i32 = -8;

pub const TEX_SPECIAL: i32 = 1;

pub enum BspError {
    TOO_SMALL,
    BAD_VERSION,
    BAD_LUMP,
    BAD_DATA,
}

pub struct BspMipTex {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub w_mask: usize,
    pub h_mask: usize,
    pub w_shift: u32,
    pub is_pot: bool,
    pub pixels: Vec<u8>,
    pub is_sky: bool,
    pub is_turb: bool,
    pub anim_seq: Vec<usize>,
}

pub struct BspNode {
    pub planenum: usize,
    pub children: [i16; 2],
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub firstface: usize,
    pub numfaces: usize,
}

pub struct BspClipNode {
    pub planenum: usize,
    pub children: [i16; 2],
}

pub struct BspTexInfo {
    pub vecs: [[f32; 4]; 2],
    pub miptex: usize,
    pub flags: i32,
}

pub struct BspFace {
    pub planenum: usize,
    pub side: i16,
    pub firstedge: usize,
    pub numedges: usize,
    pub texinfo: usize,
    pub styles: [u8; 4],
    pub lightofs: i32,
    pub texturemins: [i32; 2],
    pub extents: [i32; 2],
    pub light_w: usize,
    pub light_h: usize,
}

pub struct BspLeaf {
    pub contents: i32,
    pub visofs: i32,
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub firstmarksurface: usize,
    pub nummarksurfaces: usize,
    pub ambient_level: [u8; 4],
}

pub struct BspSubModel {
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub origin: [f32; 3],
    pub headnode: [i32; MAX_MAP_HULLS],
    pub visleafs: i32,
    pub firstface: usize,
    pub numfaces: usize,
}

pub struct BspModel {
    pub name: String,
    pub entities_text: String,
    pub planes: Vec<Plane>,
    pub textures: Vec<BspMipTex>,
    pub vertices: Vec<[f32; 3]>,
    pub visibility: Vec<u8>,
    pub nodes: Vec<BspNode>,
    pub texinfos: Vec<BspTexInfo>,
    pub faces: Vec<BspFace>,
    pub lighting: Vec<u8>,
    pub clipnodes: Vec<BspClipNode>,
    pub hull0_clipnodes: Vec<BspClipNode>,
    pub leafs: Vec<BspLeaf>,
    pub marksurfaces: Vec<u16>,
    pub edges: Vec<[u16; 2]>,
    pub surfedges: Vec<i32>,
    pub submodels: Vec<BspSubModel>,
}

fn lump_slice<'a>(data: &'a [u8], lumps: &[(usize, usize); HEADER_LUMPS], id: usize) -> Result<&'a [u8], BspError> {
    let ofs = lumps[id].0;
    let len = lumps[id].1;
    if ofs > data.len() || len > data.len() - ofs {
        return Err(BspError::BAD_LUMP);
    }
    Ok(&data[ofs..ofs + len])
}

fn pot_bit_shift(dim: u32) -> u32 {
    let mut sh: u32 = 0;
    while sh < 16 && (1u32 << sh) < dim {
        sh = sh + 1;
    }
    sh
}

fn make_checker_texture(name: &str) -> BspMipTex {
    let mut pixels: Vec<u8> = Vec::new();
    pixels.resize(16 * 16, 0u8);
    let mut y: usize = 0;
    while y < 16 {
        let mut x: usize = 0;
        while x < 16 {
            let bright = ((x >> 3) ^ (y >> 3)) & 1;
            pixels[y * 16 + x] = if bright != 0 { 15 } else { 0 };
            x = x + 1;
        }
        y = y + 1;
    }
    BspMipTex {
        name: String::from(name),
        width: 16,
        height: 16,
        w_mask: 15,
        h_mask: 15,
        w_shift: 4,
        is_pot: true,
        pixels: pixels,
        is_sky: false,
        is_turb: false,
        anim_seq: Vec::new(),
    }
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    if sb.len() < pb.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < pb.len() {
        if ascii_lower_byte(sb[i]) != ascii_lower_byte(pb[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

impl BspModel {
    pub fn parse(name: &str, data: &[u8]) -> Result<BspModel, BspError> {
        if data.len() < 4 + HEADER_LUMPS * 8 {
            return Err(BspError::TOO_SMALL);
        }
        let version = match read_i32_le(data, 0) {
            Some(v) => v,
            None => return Err(BspError::TOO_SMALL),
        };
        if version != BSP_VERSION {
            return Err(BspError::BAD_VERSION);
        }

        let mut lumps = [(0usize, 0usize); HEADER_LUMPS];
        let mut li: usize = 0;
        while li < HEADER_LUMPS {
            let ofs = match read_u32_le(data, 4 + li * 8) {
                Some(v) => v as usize,
                None => return Err(BspError::BAD_LUMP),
            };
            let len = match read_u32_le(data, 8 + li * 8) {
                Some(v) => v as usize,
                None => return Err(BspError::BAD_LUMP),
            };
            if ofs > data.len() || len > data.len() - ofs {
                return Err(BspError::BAD_LUMP);
            }
            lumps[li] = (ofs, len);
            li = li + 1;
        }

        // Entities lump
        let ent_bytes = lump_slice(data, &lumps, LUMP_ENTITIES)?;
        let mut entities_text = String::new();
        let mut ei: usize = 0;
        while ei < ent_bytes.len() {
            let b = ent_bytes[ei];
            if b == 0 {
                break;
            }
            if b == b'\n' || b == b'\r' || b == b'\t' || (b >= 32 && b < 127) {
                entities_text.push(b as char);
            }
            ei = ei + 1;
        }

        // Planes (20 bytes each)
        let plane_bytes = lump_slice(data, &lumps, LUMP_PLANES)?;
        if plane_bytes.len() % 20 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_planes = plane_bytes.len() / 20;
        let mut planes: Vec<Plane> = Vec::new();
        let mut pi: usize = 0;
        while pi < num_planes {
            let base = pi * 20;
            let nx = read_f32_le(plane_bytes, base).unwrap_or(0.0);
            let ny = read_f32_le(plane_bytes, base + 4).unwrap_or(0.0);
            let nz = read_f32_le(plane_bytes, base + 8).unwrap_or(0.0);
            let dist = read_f32_le(plane_bytes, base + 12).unwrap_or(0.0);
            let ptype = read_i32_le(plane_bytes, base + 16).unwrap_or(0) as u8;
            planes.push(Plane::new([nx, ny, nz], dist, ptype));
            pi = pi + 1;
        }

        // Textures (dmiptexlump_t)
        let tex_bytes = lump_slice(data, &lumps, LUMP_TEXTURES)?;
        let mut textures: Vec<BspMipTex> = Vec::new();
        if tex_bytes.len() >= 4 {
            let num_tex = read_i32_le(tex_bytes, 0).unwrap_or(0);
            if num_tex > 0 {
                let count = num_tex as usize;
                let mut ti: usize = 0;
                while ti < count {
                    let ptr_ofs = 4 + ti * 4;
                    let mip_ofs = read_i32_le(tex_bytes, ptr_ofs).unwrap_or(-1);
                    if mip_ofs < 0 || (mip_ofs as usize) + 40 > tex_bytes.len() {
                        textures.push(make_checker_texture("missing"));
                    } else {
                        let m = mip_ofs as usize;
                        let tname = cstr_from_fixed(&tex_bytes[m..m + 16]);
                        let tw = read_u32_le(tex_bytes, m + 16).unwrap_or(0);
                        let th = read_u32_le(tex_bytes, m + 20).unwrap_or(0);
                        let ofs0 = read_u32_le(tex_bytes, m + 24).unwrap_or(0) as usize;
                        let pix_count = (tw as usize).saturating_mul(th as usize);
                        if tw == 0
                            || th == 0
                            || tw > 2048
                            || th > 2048
                            || ofs0 == 0
                            || m + ofs0 > tex_bytes.len()
                            || pix_count > tex_bytes.len() - (m + ofs0)
                        {
                            textures.push(make_checker_texture(&tname));
                        } else {
                            let mut pixels: Vec<u8> = Vec::new();
                            pixels.extend_from_slice(&tex_bytes[m + ofs0..m + ofs0 + pix_count]);
                            let is_sky = starts_with_ci(&tname, "sky");
                            let is_turb = tname.starts_with("*");
                            let is_pot = (tw & (tw - 1)) == 0 && (th & (th - 1)) == 0;
                            let w_shift = if is_pot { pot_bit_shift(tw) } else { 0 };
                            textures.push(BspMipTex {
                                name: tname,
                                width: tw,
                                height: th,
                                w_mask: (tw - 1) as usize,
                                h_mask: (th - 1) as usize,
                                w_shift: w_shift,
                                is_pot: is_pot,
                                pixels: pixels,
                                is_sky: is_sky,
                                is_turb: is_turb,
                                anim_seq: Vec::new(),
                            });
                        }
                    }
                    ti = ti + 1;
                }
            }
        }
        link_animated_textures(&mut textures);

        // Vertices (12 bytes each)
        let vert_bytes = lump_slice(data, &lumps, LUMP_VERTEXES)?;
        if vert_bytes.len() % 12 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_verts = vert_bytes.len() / 12;
        let mut vertices: Vec<[f32; 3]> = Vec::new();
        let mut vi: usize = 0;
        while vi < num_verts {
            let base = vi * 12;
            let x = read_f32_le(vert_bytes, base).unwrap_or(0.0);
            let y = read_f32_le(vert_bytes, base + 4).unwrap_or(0.0);
            let z = read_f32_le(vert_bytes, base + 8).unwrap_or(0.0);
            vertices.push([x, y, z]);
            vi = vi + 1;
        }

        // Visibility
        let vis_slice = lump_slice(data, &lumps, LUMP_VISIBILITY)?;
        let mut visibility: Vec<u8> = Vec::new();
        visibility.extend_from_slice(vis_slice);

        // Nodes (24 bytes each)
        let node_bytes = lump_slice(data, &lumps, LUMP_NODES)?;
        if node_bytes.len() % 24 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_nodes = node_bytes.len() / 24;
        let mut nodes: Vec<BspNode> = Vec::new();
        let mut ni: usize = 0;
        while ni < num_nodes {
            let base = ni * 24;
            let planenum = read_u32_le(node_bytes, base).unwrap_or(0) as usize;
            let c0 = read_i16_le(node_bytes, base + 4).unwrap_or(-1);
            let c1 = read_i16_le(node_bytes, base + 6).unwrap_or(-1);
            let min0 = read_i16_le(node_bytes, base + 8).unwrap_or(0) as f32;
            let min1 = read_i16_le(node_bytes, base + 10).unwrap_or(0) as f32;
            let min2 = read_i16_le(node_bytes, base + 12).unwrap_or(0) as f32;
            let max0 = read_i16_le(node_bytes, base + 14).unwrap_or(0) as f32;
            let max1 = read_i16_le(node_bytes, base + 16).unwrap_or(0) as f32;
            let max2 = read_i16_le(node_bytes, base + 18).unwrap_or(0) as f32;
            let firstface = read_u16_le(node_bytes, base + 20).unwrap_or(0) as usize;
            let numfaces = read_u16_le(node_bytes, base + 22).unwrap_or(0) as usize;
            nodes.push(BspNode {
                planenum: planenum,
                children: [c0, c1],
                mins: [min0, min1, min2],
                maxs: [max0, max1, max2],
                firstface: firstface,
                numfaces: numfaces,
            });
            ni = ni + 1;
        }

        // Texinfo (40 bytes each)
        let ti_bytes = lump_slice(data, &lumps, LUMP_TEXINFO)?;
        if ti_bytes.len() % 40 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_ti = ti_bytes.len() / 40;
        let mut texinfos: Vec<BspTexInfo> = Vec::new();
        let mut tii: usize = 0;
        while tii < num_ti {
            let base = tii * 40;
            let s0 = read_f32_le(ti_bytes, base).unwrap_or(0.0);
            let s1 = read_f32_le(ti_bytes, base + 4).unwrap_or(0.0);
            let s2 = read_f32_le(ti_bytes, base + 8).unwrap_or(0.0);
            let s3 = read_f32_le(ti_bytes, base + 12).unwrap_or(0.0);
            let t0 = read_f32_le(ti_bytes, base + 16).unwrap_or(0.0);
            let t1 = read_f32_le(ti_bytes, base + 20).unwrap_or(0.0);
            let t2 = read_f32_le(ti_bytes, base + 24).unwrap_or(0.0);
            let t3 = read_f32_le(ti_bytes, base + 28).unwrap_or(0.0);
            let miptex = read_i32_le(ti_bytes, base + 32).unwrap_or(0);
            let flags = read_i32_le(ti_bytes, base + 36).unwrap_or(0);
            let mip_idx = if miptex < 0 { 0 } else { miptex as usize };
            texinfos.push(BspTexInfo {
                vecs: [[s0, s1, s2, s3], [t0, t1, t2, t3]],
                miptex: mip_idx,
                flags: flags,
            });
            tii = tii + 1;
        }

        // Edges (4 bytes each)
        let edge_bytes = lump_slice(data, &lumps, LUMP_EDGES)?;
        if edge_bytes.len() % 4 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_edges = edge_bytes.len() / 4;
        let mut edges: Vec<[u16; 2]> = Vec::new();
        let mut edi: usize = 0;
        while edi < num_edges {
            let v0 = read_u16_le(edge_bytes, edi * 4).unwrap_or(0);
            let v1 = read_u16_le(edge_bytes, edi * 4 + 2).unwrap_or(0);
            edges.push([v0, v1]);
            edi = edi + 1;
        }

        // Surfedges (4 bytes each)
        let se_bytes = lump_slice(data, &lumps, LUMP_SURFEDGES)?;
        if se_bytes.len() % 4 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_se = se_bytes.len() / 4;
        let mut surfedges: Vec<i32> = Vec::new();
        let mut sei: usize = 0;
        while sei < num_se {
            let se = read_i32_le(se_bytes, sei * 4).unwrap_or(0);
            surfedges.push(se);
            sei = sei + 1;
        }

        // Faces (20 bytes each) + CalcSurfaceExtents
        let face_bytes = lump_slice(data, &lumps, LUMP_FACES)?;
        if face_bytes.len() % 20 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_faces = face_bytes.len() / 20;
        let mut faces: Vec<BspFace> = Vec::new();
        let mut fi: usize = 0;
        while fi < num_faces {
            let base = fi * 20;
            let planenum = read_u16_le(face_bytes, base).unwrap_or(0) as usize;
            let side = read_i16_le(face_bytes, base + 2).unwrap_or(0);
            let firstedge = read_i32_le(face_bytes, base + 4).unwrap_or(0).max(0) as usize;
            let numedges = read_i16_le(face_bytes, base + 8).unwrap_or(0).max(0) as usize;
            let texinfo = read_i16_le(face_bytes, base + 10).unwrap_or(0).max(0) as usize;
            let styles = [
                face_bytes[base + 12],
                face_bytes[base + 13],
                face_bytes[base + 14],
                face_bytes[base + 15],
            ];
            let lightofs = read_i32_le(face_bytes, base + 16).unwrap_or(-1);

            let (tmins, exts) = calc_surface_extents(
                firstedge,
                numedges,
                texinfo,
                &texinfos,
                &surfedges,
                &edges,
                &vertices,
            );
            let light_w = ((exts[0] >> 4) + 1).max(1) as usize;
            let light_h = ((exts[1] >> 4) + 1).max(1) as usize;

            faces.push(BspFace {
                planenum: planenum,
                side: side,
                firstedge: firstedge,
                numedges: numedges,
                texinfo: texinfo,
                styles: styles,
                lightofs: lightofs,
                texturemins: tmins,
                extents: exts,
                light_w: light_w,
                light_h: light_h,
            });
            fi = fi + 1;
        }

        // Lighting
        let light_slice = lump_slice(data, &lumps, LUMP_LIGHTING)?;
        let mut lighting: Vec<u8> = Vec::new();
        lighting.extend_from_slice(light_slice);

        // Clipnodes (8 bytes each)
        let cn_bytes = lump_slice(data, &lumps, LUMP_CLIPNODES)?;
        if cn_bytes.len() % 8 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_cn = cn_bytes.len() / 8;
        let mut clipnodes: Vec<BspClipNode> = Vec::new();
        let mut ci: usize = 0;
        while ci < num_cn {
            let base = ci * 8;
            let planenum = read_u32_le(cn_bytes, base).unwrap_or(0) as usize;
            let c0 = read_i16_le(cn_bytes, base + 4).unwrap_or(-1);
            let c1 = read_i16_le(cn_bytes, base + 6).unwrap_or(-1);
            clipnodes.push(BspClipNode {
                planenum: planenum,
                children: [c0, c1],
            });
            ci = ci + 1;
        }

        // Leafs (28 bytes each)
        let leaf_bytes = lump_slice(data, &lumps, LUMP_LEAFS)?;
        if leaf_bytes.len() % 28 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_leafs = leaf_bytes.len() / 28;
        let mut leafs: Vec<BspLeaf> = Vec::new();
        let mut lfi: usize = 0;
        while lfi < num_leafs {
            let base = lfi * 28;
            let contents = read_i32_le(leaf_bytes, base).unwrap_or(CONTENTS_SOLID);
            let visofs = read_i32_le(leaf_bytes, base + 4).unwrap_or(-1);
            let min0 = read_i16_le(leaf_bytes, base + 8).unwrap_or(0) as f32;
            let min1 = read_i16_le(leaf_bytes, base + 10).unwrap_or(0) as f32;
            let min2 = read_i16_le(leaf_bytes, base + 12).unwrap_or(0) as f32;
            let max0 = read_i16_le(leaf_bytes, base + 14).unwrap_or(0) as f32;
            let max1 = read_i16_le(leaf_bytes, base + 16).unwrap_or(0) as f32;
            let max2 = read_i16_le(leaf_bytes, base + 18).unwrap_or(0) as f32;
            let firstms = read_u16_le(leaf_bytes, base + 20).unwrap_or(0) as usize;
            let numms = read_u16_le(leaf_bytes, base + 22).unwrap_or(0) as usize;
            let amb = [
                leaf_bytes[base + 24],
                leaf_bytes[base + 25],
                leaf_bytes[base + 26],
                leaf_bytes[base + 27],
            ];
            leafs.push(BspLeaf {
                contents: contents,
                visofs: visofs,
                mins: [min0, min1, min2],
                maxs: [max0, max1, max2],
                firstmarksurface: firstms,
                nummarksurfaces: numms,
                ambient_level: amb,
            });
            lfi = lfi + 1;
        }

        // Build hull 0 clipnodes from render nodes (Mod_MakeHull0).
        let mut hull0_clipnodes: Vec<BspClipNode> = Vec::new();
        let mut h0: usize = 0;
        while h0 < nodes.len() {
            let mut ch = [0i16; 2];
            let mut side: usize = 0;
            while side < 2 {
                let c = nodes[h0].children[side];
                if c < 0 {
                    let leaf_idx = (-c - 1) as usize;
                    if leaf_idx < leafs.len() {
                        ch[side] = leafs[leaf_idx].contents as i16;
                    } else {
                        ch[side] = CONTENTS_SOLID as i16;
                    }
                } else {
                    ch[side] = c;
                }
                side = side + 1;
            }
            hull0_clipnodes.push(BspClipNode {
                planenum: nodes[h0].planenum,
                children: ch,
            });
            h0 = h0 + 1;
        }

        // Marksurfaces (2 bytes each)
        let ms_bytes = lump_slice(data, &lumps, LUMP_MARKSURFACES)?;
        if ms_bytes.len() % 2 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_ms = ms_bytes.len() / 2;
        let mut marksurfaces: Vec<u16> = Vec::new();
        let mut msi: usize = 0;
        while msi < num_ms {
            marksurfaces.push(read_u16_le(ms_bytes, msi * 2).unwrap_or(0));
            msi = msi + 1;
        }

        // Submodels (64 bytes each)
        let sm_bytes = lump_slice(data, &lumps, LUMP_MODELS)?;
        if sm_bytes.len() % 64 != 0 {
            return Err(BspError::BAD_DATA);
        }
        let num_sm = sm_bytes.len() / 64;
        let mut submodels: Vec<BspSubModel> = Vec::new();
        let mut smi: usize = 0;
        while smi < num_sm {
            let base = smi * 64;
            let mins = [
                read_f32_le(sm_bytes, base).unwrap_or(0.0),
                read_f32_le(sm_bytes, base + 4).unwrap_or(0.0),
                read_f32_le(sm_bytes, base + 8).unwrap_or(0.0),
            ];
            let maxs = [
                read_f32_le(sm_bytes, base + 12).unwrap_or(0.0),
                read_f32_le(sm_bytes, base + 16).unwrap_or(0.0),
                read_f32_le(sm_bytes, base + 20).unwrap_or(0.0),
            ];
            let origin = [
                read_f32_le(sm_bytes, base + 24).unwrap_or(0.0),
                read_f32_le(sm_bytes, base + 28).unwrap_or(0.0),
                read_f32_le(sm_bytes, base + 32).unwrap_or(0.0),
            ];
            let headnode = [
                read_i32_le(sm_bytes, base + 36).unwrap_or(0),
                read_i32_le(sm_bytes, base + 40).unwrap_or(0),
                read_i32_le(sm_bytes, base + 44).unwrap_or(0),
                read_i32_le(sm_bytes, base + 48).unwrap_or(0),
            ];
            let visleafs = read_i32_le(sm_bytes, base + 52).unwrap_or(0);
            let firstface = read_i32_le(sm_bytes, base + 56).unwrap_or(0).max(0) as usize;
            let numfaces = read_i32_le(sm_bytes, base + 60).unwrap_or(0).max(0) as usize;
            submodels.push(BspSubModel {
                mins: mins,
                maxs: maxs,
                origin: origin,
                headnode: headnode,
                visleafs: visleafs,
                firstface: firstface,
                numfaces: numfaces,
            });
            smi = smi + 1;
        }

        Ok(BspModel {
            name: String::from(name),
            entities_text: entities_text,
            planes: planes,
            textures: textures,
            vertices: vertices,
            visibility: visibility,
            nodes: nodes,
            texinfos: texinfos,
            faces: faces,
            lighting: lighting,
            clipnodes: clipnodes,
            hull0_clipnodes: hull0_clipnodes,
            leafs: leafs,
            marksurfaces: marksurfaces,
            edges: edges,
            surfedges: surfedges,
            submodels: submodels,
        })
    }

    pub fn point_in_leaf(&self, p: [f32; 3]) -> usize {
        if self.nodes.is_empty() || self.leafs.is_empty() {
            return 0;
        }
        let mut node_idx: i32 = 0;
        let mut guard: usize = 0;
        while node_idx >= 0 && guard < 4096 {
            guard = guard + 1;
            let ni = node_idx as usize;
            if ni >= self.nodes.len() {
                return 0;
            }
            let pnum = self.nodes[ni].planenum;
            if pnum >= self.planes.len() {
                return 0;
            }
            let d = self.planes[pnum].dot_point(p);
            if d >= 0.0 {
                node_idx = self.nodes[ni].children[0] as i32;
            } else {
                node_idx = self.nodes[ni].children[1] as i32;
            }
        }
        let leaf = (-node_idx - 1) as usize;
        if leaf < self.leafs.len() {
            leaf
        } else {
            0
        }
    }

    // Decompress Quake RLE PVS bitset for `leaf_idx` (Mod_DecompressVis).
    pub fn leaf_pvs(&self, leaf_idx: usize) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        self.leaf_pvs_into(leaf_idx, &mut out);
        out
    }

    pub fn leaf_pvs_into(&self, leaf_idx: usize, out: &mut Vec<u8>) {
        out.clear();
        let row = (self.leafs.len() + 7) >> 3;
        if row == 0 {
            return;
        }
        if leaf_idx == 0 || leaf_idx >= self.leafs.len() {
            out.resize(row, 0xffu8);
            return;
        }
        let visofs = self.leafs[leaf_idx].visofs;
        if visofs < 0 || (visofs as usize) >= self.visibility.len() {
            out.resize(row, 0xffu8);
            return;
        }
        let mut src = visofs as usize;
        while out.len() < row {
            if src >= self.visibility.len() {
                out.push(0u8);
                continue;
            }
            let b = self.visibility[src];
            if b != 0 {
                out.push(b);
                src = src + 1;
            } else {
                if src + 1 >= self.visibility.len() {
                    break;
                }
                let mut zero_run = self.visibility[src + 1] as usize;
                src = src + 2;
                while zero_run > 0 && out.len() < row {
                    out.push(0u8);
                    zero_run = zero_run - 1;
                }
            }
        }
        while out.len() < row {
            out.push(0u8);
        }
    }

    pub fn pvs_leaf_visible(pvs: &[u8], leaf_idx: usize) -> bool {
        if leaf_idx == 0 {
            return false;
        }
        let bit = leaf_idx - 1;
        let byte_idx = bit >> 3;
        if byte_idx >= pvs.len() {
            return true;
        }
        (pvs[byte_idx] & (1u8 << (bit & 7))) != 0
    }

    pub fn face_vertex(&self, surfedge_idx: usize) -> Option<[f32; 3]> {
        if surfedge_idx >= self.surfedges.len() {
            return None;
        }
        let se = self.surfedges[surfedge_idx];
        let v_idx = if se >= 0 {
            let e = se as usize;
            if e >= self.edges.len() {
                return None;
            }
            self.edges[e][0] as usize
        } else {
            let e = (-se) as usize;
            if e >= self.edges.len() {
                return None;
            }
            self.edges[e][1] as usize
        };
        if v_idx < self.vertices.len() {
            Some(self.vertices[v_idx])
        } else {
            None
        }
    }
}

fn calc_surface_extents(
    firstedge: usize,
    numedges: usize,
    texinfo: usize,
    texinfos: &[BspTexInfo],
    surfedges: &[i32],
    edges: &[[u16; 2]],
    vertices: &[[f32; 3]],
) -> ([i32; 2], [i32; 2]) {
    if texinfo >= texinfos.len() || numedges == 0 {
        return ([0, 0], [16, 16]);
    }
    let ti = &texinfos[texinfo];
    let mut mins = [999999.0f32, 999999.0f32];
    let mut maxs = [-999999.0f32, -999999.0f32];
    let mut i: usize = 0;
    while i < numedges {
        if firstedge + i >= surfedges.len() {
            break;
        }
        let se = surfedges[firstedge + i];
        let v_idx = if se >= 0 {
            let e = se as usize;
            if e >= edges.len() {
                i = i + 1;
                continue;
            }
            edges[e][0] as usize
        } else {
            let e = (-se) as usize;
            if e >= edges.len() {
                i = i + 1;
                continue;
            }
            edges[e][1] as usize
        };
        if v_idx < vertices.len() {
            let v = vertices[v_idx];
            let mut axis: usize = 0;
            while axis < 2 {
                let val = v[0] * ti.vecs[axis][0]
                    + v[1] * ti.vecs[axis][1]
                    + v[2] * ti.vecs[axis][2]
                    + ti.vecs[axis][3];
                if val < mins[axis] {
                    mins[axis] = val;
                }
                if val > maxs[axis] {
                    maxs[axis] = val;
                }
                axis = axis + 1;
            }
        }
        i = i + 1;
    }
    if mins[0] > maxs[0] {
        return ([0, 0], [16, 16]);
    }
    let mut tmins = [0i32; 2];
    let mut exts = [16i32; 2];
    let mut axis: usize = 0;
    while axis < 2 {
        let bmin = (mins[axis] / 16.0).floor() as i32;
        let bmax = (maxs[axis] / 16.0).ceil() as i32;
        tmins[axis] = bmin * 16;
        let e = (bmax - bmin) * 16;
        exts[axis] = if e < 16 { 16 } else { e };
        axis = axis + 1;
    }
    (tmins, exts)
}

fn link_animated_textures(textures: &mut Vec<BspMipTex>) {
    let count = textures.len();
    let mut i: usize = 0;
    while i < count {
        let nb = textures[i].name.as_bytes();
        if nb.len() >= 3 && nb[0] == b'+' && nb[1] >= b'0' && nb[1] <= b'9' {
            let mut seq: Vec<usize> = Vec::new();
            let mut digit: u8 = b'0';
            while digit <= b'9' {
                let mut found: Option<usize> = None;
                let mut j: usize = 0;
                while j < count {
                    let jb = textures[j].name.as_bytes();
                    if jb.len() == nb.len() && jb[0] == b'+' && jb[1] == digit {
                        let mut same = true;
                        let mut k: usize = 2;
                        while k < nb.len() {
                            if ascii_lower_byte(jb[k]) != ascii_lower_byte(nb[k]) {
                                same = false;
                                break;
                            }
                            k = k + 1;
                        }
                        if same {
                            found = Some(j);
                            break;
                        }
                    }
                    j = j + 1;
                }
                match found {
                    Some(idx) => seq.push(idx),
                    None => break,
                }
                digit = digit + 1;
            }
            if seq.len() > 1 {
                textures[i].anim_seq = seq;
            }
        }
        i = i + 1;
    }
}

impl BspModel {
    pub fn animated_texture_idx(&self, base_idx: usize, time: f32) -> usize {
        if base_idx >= self.textures.len() {
            return base_idx;
        }
        let seq = &self.textures[base_idx].anim_seq;
        if seq.len() <= 1 {
            return base_idx;
        }
        let frame = ((time * 5.0) as usize) % seq.len();
        seq[frame]
    }
}

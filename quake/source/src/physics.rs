// Quake BSP hull collision, entity physics, and player movement
// (world.c, sv_phys.c, sv_user.c, sv_move.c).

use crate::bsp::{BspClipNode, BspModel, CONTENTS_EMPTY, CONTENTS_LAVA, CONTENTS_SLIME, CONTENTS_SOLID, CONTENTS_WATER};
use crate::progs::{
    BuiltinEffects, BuiltinTraceResult, ProgsVm, EV_ABSMAX, EV_ABSMIN, EV_ANGLES, EV_AVELOCITY,
    EV_BLOCKED, EV_BUTTON2, EV_ENEMY, EV_FLAGS, EV_GOALENTITY, EV_GROUNDENTITY, EV_IDEAL_YAW,
    EV_LTIME, EV_MAXS, EV_MINS, EV_MOVETYPE, EV_NEXTTHINK, EV_ORIGIN, EV_SOLID, EV_THINK,
    EV_TOUCH, EV_VELOCITY, EV_V_ANGLE, EV_WATERLEVEL, EV_WATERTYPE, EV_YAW_SPEED, GL_FRAMETIME,
    GL_OTHER, GL_SELF, GL_TIME,
};
use crate::qmath::{
    angle_vectors, anglemod, vec3_add, vec3_dot, vec3_length, vec3_ma, vec3_scale, vec3_sub,
    DEG2RAD,
};

pub const DIST_EPSILON: f32 = 0.03125;
pub const STOP_EPSILON: f32 = 0.1;
pub const STEPSIZE: f32 = 18.0;

pub const MOVETYPE_NONE: i32 = 0;
pub const MOVETYPE_ANGLENOCLIP: i32 = 1;
pub const MOVETYPE_ANGLECLIP: i32 = 2;
pub const MOVETYPE_WALK: i32 = 3;
pub const MOVETYPE_STEP: i32 = 4;
pub const MOVETYPE_FLY: i32 = 5;
pub const MOVETYPE_TOSS: i32 = 6;
pub const MOVETYPE_PUSH: i32 = 7;
pub const MOVETYPE_NOCLIP: i32 = 8;
pub const MOVETYPE_FLYMISSILE: i32 = 9;
pub const MOVETYPE_BOUNCE: i32 = 10;

pub const SOLID_NOT: i32 = 0;
pub const SOLID_TRIGGER: i32 = 1;
pub const SOLID_BBOX: i32 = 2;
pub const SOLID_SLIDEBOX: i32 = 3;
pub const SOLID_BSP: i32 = 4;

pub const FL_FLY: i32 = 1;
pub const FL_SWIM: i32 = 2;
pub const FL_CLIENT: i32 = 8;
pub const FL_INWATER: i32 = 16;
pub const FL_MONSTER: i32 = 32;
pub const FL_GODMODE: i32 = 64;
pub const FL_NOTARGET: i32 = 128;
pub const FL_ONGROUND: i32 = 512;
pub const FL_PARTIALGROUND: i32 = 1024;
pub const FL_WATERJUMP: i32 = 2048;
pub const FL_JUMPRELEASED: i32 = 4096;

pub const MOVE_NORMAL: i32 = 0;
pub const MOVE_NOMONSTERS: i32 = 1;
pub const MOVE_MISSILE: i32 = 2;

pub struct UserCmd {
    pub viewangles: [f32; 3],
    pub forwardmove: f32,
    pub sidemove: f32,
    pub upmove: f32,
    pub buttons: u8,
    pub impulse: u8,
}

impl UserCmd {
    pub fn zero() -> UserCmd {
        UserCmd {
            viewangles: [0.0, 0.0, 0.0],
            forwardmove: 0.0,
            sidemove: 0.0,
            upmove: 0.0,
            buttons: 0,
            impulse: 0,
        }
    }
}

pub struct PhysParams {
    pub gravity: f32,
    pub maxspeed: f32,
    pub friction: f32,
    pub stopspeed: f32,
    pub accelerate: f32,
    pub edgefriction: f32,
}

impl PhysParams {
    pub fn standard() -> PhysParams {
        PhysParams {
            gravity: 800.0,
            maxspeed: 320.0,
            friction: 4.0,
            stopspeed: 100.0,
            accelerate: 10.0,
            edgefriction: 2.0,
        }
    }
}

fn hull_clipnodes(bsp: &BspModel, hull_num: usize) -> &[BspClipNode] {
    if hull_num == 0 {
        &bsp.hull0_clipnodes
    } else {
        &bsp.clipnodes
    }
}

pub fn select_hull_for_box(mins: [f32; 3], maxs: [f32; 3]) -> usize {
    let size_x = maxs[0] - mins[0];
    if size_x < 3.0 {
        0
    } else if size_x <= 32.0 {
        1
    } else {
        2
    }
}

pub fn hull_mins_for_index(hull_num: usize) -> [f32; 3] {
    if hull_num == 1 {
        [-16.0, -16.0, -24.0]
    } else if hull_num == 2 {
        [-32.0, -32.0, -24.0]
    } else {
        [0.0, 0.0, 0.0]
    }
}

pub fn hull_point_contents(bsp: &BspModel, hull_num: usize, mut num: i32, p: [f32; 3]) -> i32 {
    let nodes = hull_clipnodes(bsp, hull_num);
    let mut guard: usize = 0;
    while num >= 0 && guard < 1024 {
        let idx = num as usize;
        if idx >= nodes.len() {
            return CONTENTS_EMPTY;
        }
        let node = &nodes[idx];
        if node.planenum >= bsp.planes.len() {
            return CONTENTS_EMPTY;
        }
        let d = bsp.planes[node.planenum].dot_point(p);
        if d < 0.0 {
            num = node.children[1] as i32;
        } else {
            num = node.children[0] as i32;
        }
        guard = guard + 1;
    }
    num
}

pub fn recursive_hull_check(
    bsp: &BspModel,
    hull_num: usize,
    num: i32,
    p1f: f32,
    p2f: f32,
    p1: [f32; 3],
    p2: [f32; 3],
    trace: &mut BuiltinTraceResult,
    depth: usize,
) -> bool {
    recursive_hull_check_with_root(bsp, hull_num, 0, num, p1f, p2f, p1, p2, trace, depth)
}

fn recursive_hull_check_with_root(
    bsp: &BspModel,
    hull_num: usize,
    root_head: i32,
    num: i32,
    p1f: f32,
    p2f: f32,
    p1: [f32; 3],
    p2: [f32; 3],
    trace: &mut BuiltinTraceResult,
    depth: usize,
) -> bool {
    if depth > 64 {
        return true;
    }
    if num < 0 {
        if num != CONTENTS_SOLID {
            trace.allsolid = false;
            if num == CONTENTS_EMPTY {
                trace.inopen = true;
            } else {
                trace.inwater = true;
            }
        } else {
            trace.startsolid = true;
        }
        return true;
    }

    let nodes = hull_clipnodes(bsp, hull_num);
    let idx = num as usize;
    if idx >= nodes.len() {
        return true;
    }
    let node_planenum = nodes[idx].planenum;
    let node_c0 = nodes[idx].children[0] as i32;
    let node_c1 = nodes[idx].children[1] as i32;
    if node_planenum >= bsp.planes.len() {
        return true;
    }
    let t1 = bsp.planes[node_planenum].dot_point(p1);
    let t2 = bsp.planes[node_planenum].dot_point(p2);

    if t1 >= 0.0 && t2 >= 0.0 {
        return recursive_hull_check_with_root(bsp, hull_num, root_head, node_c0, p1f, p2f, p1, p2, trace, depth + 1);
    }
    if t1 < 0.0 && t2 < 0.0 {
        return recursive_hull_check_with_root(bsp, hull_num, root_head, node_c1, p1f, p2f, p1, p2, trace, depth + 1);
    }

    let denom = t1 - t2;
    let mut frac = if denom.abs() < 0.000001 {
        0.0
    } else if t1 < 0.0 {
        (t1 + DIST_EPSILON) / denom
    } else {
        (t1 - DIST_EPSILON) / denom
    };
    if frac < 0.0 {
        frac = 0.0;
    }
    if frac > 1.0 {
        frac = 1.0;
    }

    let midf = p1f + (p2f - p1f) * frac;
    let mid = [
        p1[0] + frac * (p2[0] - p1[0]),
        p1[1] + frac * (p2[1] - p1[1]),
        p1[2] + frac * (p2[2] - p1[2]),
    ];

    let side = if t1 < 0.0 { 1 } else { 0 };
    let first_child = if side == 0 { node_c0 } else { node_c1 };
    let second_child = if side == 0 { node_c1 } else { node_c0 };

    if !recursive_hull_check_with_root(bsp, hull_num, root_head, first_child, p1f, midf, p1, mid, trace, depth + 1) {
        return false;
    }

    if hull_point_contents(bsp, hull_num, second_child, mid) != CONTENTS_SOLID {
        return recursive_hull_check_with_root(bsp, hull_num, root_head, second_child, midf, p2f, mid, p2, trace, depth + 1);
    }

    if trace.allsolid {
        return false;
    }

    let pnorm = bsp.planes[node_planenum].normal;
    let pdist = bsp.planes[node_planenum].dist;
    if side == 0 {
        trace.plane_normal = pnorm;
        trace.plane_dist = pdist;
    } else {
        trace.plane_normal = [-pnorm[0], -pnorm[1], -pnorm[2]];
        trace.plane_dist = -pdist;
    }

    let mut back_frac = frac;
    let mut adj_mid = mid;
    let mut adj_midf = midf;
    let mut back_guard: usize = 0;
    while hull_point_contents(bsp, hull_num, root_head, adj_mid) == CONTENTS_SOLID && back_guard < 32 {
        back_frac = back_frac - 0.1;
        if back_frac < 0.0 {
            trace.fraction = adj_midf;
            trace.endpos = adj_mid;
            return false;
        }
        adj_midf = p1f + (p2f - p1f) * back_frac;
        adj_mid = [
            p1[0] + back_frac * (p2[0] - p1[0]),
            p1[1] + back_frac * (p2[1] - p1[1]),
            p1[2] + back_frac * (p2[2] - p1[2]),
        ];
        back_guard = back_guard + 1;
    }

    trace.fraction = adj_midf;
    trace.endpos = adj_mid;
    false
}

pub fn trace_world_hull(
    bsp: &BspModel,
    start: [f32; 3],
    mins: [f32; 3],
    maxs: [f32; 3],
    end: [f32; 3],
) -> BuiltinTraceResult {
    let mut tr = BuiltinTraceResult {
        allsolid: true,
        startsolid: false,
        inopen: false,
        inwater: false,
        fraction: 1.0,
        endpos: end,
        plane_normal: [0.0, 0.0, 1.0],
        plane_dist: 0.0,
        ent_idx: 0,
    };

    if bsp.submodels.is_empty() {
        tr.allsolid = false;
        tr.inopen = true;
        return tr;
    }

    let hull_num = select_hull_for_box(mins, maxs);
    let head = bsp.submodels[0].headnode[hull_num];
    let hmins = hull_mins_for_index(hull_num);
    let offset = [
        mins[0] - hmins[0],
        mins[1] - hmins[1],
        mins[2] - hmins[2],
    ];
    let p1 = vec3_add(start, offset);
    let p2 = vec3_add(end, offset);

    let _ = recursive_hull_check_with_root(bsp, hull_num, head, head, 0.0, 1.0, p1, p2, &mut tr, 0);
    if tr.fraction == 1.0 {
        tr.endpos = end;
    } else {
        tr.endpos = vec3_sub(tr.endpos, offset);
    }
    tr
}

// Swept AABB intersection against a static entity bounding box.
fn trace_swept_aabb(
    start: [f32; 3],
    end: [f32; 3],
    box_mins: [f32; 3],
    box_maxs: [f32; 3],
) -> Option<(f32, [f32; 3], f32, bool)> {
    let mut t_enter: f32 = -1.0;
    let mut t_exit: f32 = 1.0;
    let mut hit_axis: usize = 0;
    let mut hit_sign: f32 = 1.0;
    let mut inside = true;

    let mut axis: usize = 0;
    while axis < 3 {
        let p0 = start[axis];
        let p1 = end[axis];
        let d = p1 - p0;
        let lo = box_mins[axis];
        let hi = box_maxs[axis];
        if p0 <= lo + 0.01 || p0 >= hi - 0.01 {
            inside = false;
        }
        if d.abs() < 0.000001 {
            if p0 < lo || p0 > hi {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo - p0) * inv;
            let mut t2 = (hi - p0) * inv;
            let mut s = -1.0f32;
            if t1 > t2 {
                let tmp = t1;
                t1 = t2;
                t2 = tmp;
                s = 1.0;
            }
            if t1 > t_enter {
                t_enter = t1;
                hit_axis = axis;
                hit_sign = s;
            }
            if t2 < t_exit {
                t_exit = t2;
            }
            if t_enter > t_exit {
                return None;
            }
        }
        axis = axis + 1;
    }

    if inside {
        return Some((0.0, [0.0, 0.0, 1.0], box_maxs[2], true));
    }
    if t_enter < 0.0 || t_enter >= 1.0 {
        return None;
    }
    let mut frac = t_enter - 0.001;
    if frac < 0.0 {
        frac = 0.0;
    }
    let mut normal = [0.0f32; 3];
    normal[hit_axis] = hit_sign;
    let dist = if hit_sign > 0.0 {
        box_maxs[hit_axis]
    } else {
        -box_mins[hit_axis]
    };
    Some((frac, normal, dist, false))
}

pub fn trace_submodel_hull(
    bsp: &BspModel,
    sub_idx: usize,
    ent_origin: [f32; 3],
    start: [f32; 3],
    mins: [f32; 3],
    maxs: [f32; 3],
    end: [f32; 3],
) -> BuiltinTraceResult {
    let mut tr = BuiltinTraceResult {
        allsolid: true,
        startsolid: false,
        inopen: false,
        inwater: false,
        fraction: 1.0,
        endpos: end,
        plane_normal: [0.0, 0.0, 1.0],
        plane_dist: 0.0,
        ent_idx: 0,
    };
    if sub_idx >= bsp.submodels.len() {
        tr.allsolid = false;
        tr.inopen = true;
        return tr;
    }
    let hull_num = select_hull_for_box(mins, maxs);
    let head = bsp.submodels[sub_idx].headnode[hull_num];
    let hmins = hull_mins_for_index(hull_num);
    let offset = [
        ent_origin[0] + (mins[0] - hmins[0]),
        ent_origin[1] + (mins[1] - hmins[1]),
        ent_origin[2] + (mins[2] - hmins[2]),
    ];
    let p1 = vec3_sub(start, offset);
    let p2 = vec3_sub(end, offset);
    let _ = recursive_hull_check_with_root(bsp, hull_num, head, head, 0.0, 1.0, p1, p2, &mut tr, 0);
    if tr.fraction == 1.0 {
        tr.endpos = end;
    } else {
        tr.endpos = vec3_add(tr.endpos, offset);
    }
    tr
}

fn parse_star_submodel(name: &str) -> Option<usize> {
    let b = name.as_bytes();
    if b.len() < 2 || b[0] != b'*' {
        return None;
    }
    let mut v: usize = 0;
    let mut i: usize = 1;
    while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
        v = v * 10 + ((b[i] - b'0') as usize);
        i = i + 1;
    }
    if v > 0 { Some(v) } else { None }
}

pub fn sv_move(
    bsp: &BspModel,
    vm: &ProgsVm,
    start: [f32; 3],
    mins: [f32; 3],
    maxs: [f32; 3],
    end: [f32; 3],
    move_type: i32,
    passedict: usize,
) -> BuiltinTraceResult {
    let mut best = trace_world_hull(bsp, start, mins, maxs, end);
    if best.fraction == 0.0 {
        return best;
    }

    let mut e: usize = 1;
    while e < vm.num_edicts {
        if e == passedict || vm.edicts[e].free {
            e = e + 1;
            continue;
        }
        let solid = vm.edicts[e].get_f32(EV_SOLID) as i32;
        if solid == SOLID_NOT || solid == SOLID_TRIGGER {
            e = e + 1;
            continue;
        }
        if move_type == MOVE_NOMONSTERS && solid != SOLID_BSP {
            e = e + 1;
            continue;
        }
        let eorg = vm.edicts[e].get_vec3(EV_ORIGIN);
        let emins = vm.edicts[e].get_vec3(EV_MINS);
        let emaxs = vm.edicts[e].get_vec3(EV_MAXS);

        // Authentic Quake SV_ClipMoveToEntity: trace real BSP submodel clipnodes for SOLID_BSP.
        if solid == SOLID_BSP {
            let mname = vm.string_at(vm.edicts[e].get_i32(crate::progs::EV_MODEL));
            if let Some(sub_idx) = parse_star_submodel(&mname) {
                if sub_idx < bsp.submodels.len() {
                    let subtr = trace_submodel_hull(bsp, sub_idx, eorg, start, mins, maxs, end);
                    if subtr.startsolid || subtr.fraction < best.fraction {
                        best = subtr;
                        best.ent_idx = e as i32;
                    }
                    e = e + 1;
                    continue;
                }
            }
        }

        let expand = if move_type == MOVE_MISSILE && solid != SOLID_BSP {
            15.0
        } else {
            0.0
        };
        let cmins = [
            eorg[0] + emins[0] - maxs[0] - expand,
            eorg[1] + emins[1] - maxs[1] - expand,
            eorg[2] + emins[2] - maxs[2] - expand,
        ];
        let cmaxs = [
            eorg[0] + emaxs[0] - mins[0] + expand,
            eorg[1] + emaxs[1] - mins[1] + expand,
            eorg[2] + emaxs[2] - mins[2] + expand,
        ];
        if let Some((frac, norm, dist, startsolid)) = trace_swept_aabb(start, end, cmins, cmaxs) {
            if startsolid || frac < best.fraction {
                best.fraction = frac;
                best.endpos = [
                    start[0] + frac * (end[0] - start[0]),
                    start[1] + frac * (end[1] - start[1]),
                    start[2] + frac * (end[2] - start[2]),
                ];
                best.plane_normal = norm;
                best.plane_dist = dist;
                best.ent_idx = e as i32;
                if startsolid {
                    best.startsolid = true;
                    best.allsolid = true;
                }
            }
        }
        e = e + 1;
    }

    best
}

pub fn phys_clip_velocity(vel: [f32; 3], normal: [f32; 3], overbounce: f32) -> [f32; 3] {
    let backoff = vec3_dot(vel, normal) * overbounce;
    let mut out = [
        vel[0] - normal[0] * backoff,
        vel[1] - normal[1] * backoff,
        vel[2] - normal[2] * backoff,
    ];
    let mut i: usize = 0;
    while i < 3 {
        if out[i] > -STOP_EPSILON && out[i] < STOP_EPSILON {
            out[i] = 0.0;
        }
        i = i + 1;
    }
    out
}

pub fn link_edict_bounds(vm: &mut ProgsVm, ent_idx: usize) {
    if ent_idx >= vm.edicts.len() {
        return;
    }
    let org = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let mins = vm.edicts[ent_idx].get_vec3(EV_MINS);
    let maxs = vm.edicts[ent_idx].get_vec3(EV_MAXS);
    vm.edicts[ent_idx].set_vec3(
        EV_ABSMIN,
        [org[0] + mins[0] - 1.0, org[1] + mins[1] - 1.0, org[2] + mins[2] - 1.0],
    );
    vm.edicts[ent_idx].set_vec3(
        EV_ABSMAX,
        [org[0] + maxs[0] + 1.0, org[1] + maxs[1] + 1.0, org[2] + maxs[2] + 1.0],
    );
}

pub fn sv_touch_triggers(bsp: &BspModel, vm: &mut ProgsVm, ent_idx: usize, fx: &mut BuiltinEffects) {
    if ent_idx == 0 || ent_idx >= vm.num_edicts || vm.edicts[ent_idx].free {
        return;
    }
    let amin = vm.edicts[ent_idx].get_vec3(EV_ABSMIN);
    let amax = vm.edicts[ent_idx].get_vec3(EV_ABSMAX);

    let mut other: usize = 1;
    while other < vm.num_edicts {
        if other == ent_idx || vm.edicts[other].free {
            other = other + 1;
            continue;
        }
        let solid = vm.edicts[other].get_f32(EV_SOLID) as i32;
        let touch_fn = vm.edicts[other].get_i32(EV_TOUCH) as usize;
        if solid == SOLID_TRIGGER && touch_fn > 0 {
            let bmin = vm.edicts[other].get_vec3(EV_ABSMIN);
            let bmax = vm.edicts[other].get_vec3(EV_ABSMAX);
            if amin[0] <= bmax[0]
                && amax[0] >= bmin[0]
                && amin[1] <= bmax[1]
                && amax[1] >= bmin[1]
                && amin[2] <= bmax[2]
                && amax[2] >= bmin[2]
            {
                let old_self = vm.get_global_i32(GL_SELF);
                let old_other = vm.get_global_i32(GL_OTHER);
                vm.set_global_i32(GL_SELF, other as i32);
                vm.set_global_i32(GL_OTHER, ent_idx as i32);
                let _ = vm.execute_program_with_bsp(touch_fn, fx, Some(bsp));
                vm.set_global_i32(GL_SELF, old_self);
                vm.set_global_i32(GL_OTHER, old_other);
            }
        }
        other = other + 1;
    }
}

fn call_impact(bsp: &BspModel, vm: &mut ProgsVm, e1: usize, e2: usize, fx: &mut BuiltinEffects) {
    let old_self = vm.get_global_i32(GL_SELF);
    let old_other = vm.get_global_i32(GL_OTHER);
    if e1 < vm.edicts.len() && e2 < vm.edicts.len() {
        let t1 = vm.edicts[e1].get_i32(EV_TOUCH) as usize;
        if t1 > 0 && (vm.edicts[e1].get_f32(EV_SOLID) as i32) != SOLID_NOT {
            vm.set_global_i32(GL_SELF, e1 as i32);
            vm.set_global_i32(GL_OTHER, e2 as i32);
            let _ = vm.execute_program_with_bsp(t1, fx, Some(bsp));
        }
        let t2 = vm.edicts[e2].get_i32(EV_TOUCH) as usize;
        if t2 > 0 && (vm.edicts[e2].get_f32(EV_SOLID) as i32) != SOLID_NOT {
            vm.set_global_i32(GL_SELF, e2 as i32);
            vm.set_global_i32(GL_OTHER, e1 as i32);
            let _ = vm.execute_program_with_bsp(t2, fx, Some(bsp));
        }
    }
    vm.set_global_i32(GL_SELF, old_self);
    vm.set_global_i32(GL_OTHER, old_other);
}

fn sv_fly_move(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    dt: f32,
    fx: &mut BuiltinEffects,
) -> i32 {
    let mut blocked: i32 = 0;
    let mut time_left = dt;
    let mut planes = [[0.0f32; 3]; 5];
    let mut numplanes: usize = 0;
    let original_vel = vm.edicts[ent_idx].get_vec3(EV_VELOCITY);
    let primal_vel = original_vel;

    let mut bump: usize = 0;
    while bump < 4 && time_left > 0.0001 {
        let org = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
        let vel = vm.edicts[ent_idx].get_vec3(EV_VELOCITY);
        let mins = vm.edicts[ent_idx].get_vec3(EV_MINS);
        let maxs = vm.edicts[ent_idx].get_vec3(EV_MAXS);
        let end = vec3_ma(org, time_left, vel);
        let tr = sv_move(bsp, vm, org, mins, maxs, end, MOVE_NORMAL, ent_idx);

        if tr.allsolid {
            vm.edicts[ent_idx].set_vec3(EV_VELOCITY, [0.0, 0.0, 0.0]);
            return 3;
        }
        if tr.fraction > 0.0 {
            vm.edicts[ent_idx].set_vec3(EV_ORIGIN, tr.endpos);
            link_edict_bounds(vm, ent_idx);
            numplanes = 0;
        }
        if tr.fraction == 1.0 {
            break;
        }

        if tr.plane_normal[2] > 0.7 {
            blocked = blocked | 1;
            if tr.ent_idx >= 0 {
                let fl = (vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32) | FL_ONGROUND;
                vm.edicts[ent_idx].set_f32(EV_FLAGS, fl as f32);
                vm.edicts[ent_idx].set_i32(EV_GROUNDENTITY, tr.ent_idx);
            }
        }
        if tr.plane_normal[2] == 0.0 {
            blocked = blocked | 2;
        }

        call_impact(bsp, vm, ent_idx, tr.ent_idx as usize, fx);
        if vm.edicts[ent_idx].free {
            break;
        }

        time_left = time_left - time_left * tr.fraction;
        if numplanes >= 5 {
            vm.edicts[ent_idx].set_vec3(EV_VELOCITY, [0.0, 0.0, 0.0]);
            return 3;
        }
        planes[numplanes] = tr.plane_normal;
        numplanes = numplanes + 1;

        let mut new_vel = vm.edicts[ent_idx].get_vec3(EV_VELOCITY);
        let mut pi: usize = 0;
        while pi < numplanes {
            new_vel = phys_clip_velocity(original_vel, planes[pi], 1.0);
            let mut pj: usize = 0;
            let mut ok = true;
            while pj < numplanes {
                if pj != pi && vec3_dot(new_vel, planes[pj]) < 0.0 {
                    ok = false;
                    break;
                }
                pj = pj + 1;
            }
            if ok {
                break;
            }
            pi = pi + 1;
        }

        if pi == numplanes {
            if numplanes == 2 {
                let dir = [
                    planes[0][1] * planes[1][2] - planes[0][2] * planes[1][1],
                    planes[0][2] * planes[1][0] - planes[0][0] * planes[1][2],
                    planes[0][0] * planes[1][1] - planes[0][1] * planes[1][0],
                ];
                let d = vec3_dot(dir, new_vel);
                new_vel = vec3_scale(dir, d);
            } else {
                new_vel = [0.0, 0.0, 0.0];
            }
        }

        if vec3_dot(new_vel, primal_vel) <= 0.0 {
            vm.edicts[ent_idx].set_vec3(EV_VELOCITY, [0.0, 0.0, 0.0]);
            break;
        }
        vm.edicts[ent_idx].set_vec3(EV_VELOCITY, new_vel);
        bump = bump + 1;
    }

    blocked
}

fn sv_walk_move(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    dt: f32,
    fx: &mut BuiltinEffects,
) {
    let oldorg = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let oldvel = vm.edicts[ent_idx].get_vec3(EV_VELOCITY);
    let mut flags = vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32;
    let onground = (flags & FL_ONGROUND) != 0;

    let clip = sv_fly_move(bsp, vm, ent_idx, dt, fx);
    if (clip & 2) == 0 || !onground {
        return;
    }

    // Try stepping up STEPSIZE units and moving forward.
    let downorg = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let downvel = vm.edicts[ent_idx].get_vec3(EV_VELOCITY);
    vm.edicts[ent_idx].set_vec3(EV_ORIGIN, oldorg);
    vm.edicts[ent_idx].set_vec3(EV_VELOCITY, [oldvel[0], oldvel[1], 0.0]);
    let mins = vm.edicts[ent_idx].get_vec3(EV_MINS);
    let maxs = vm.edicts[ent_idx].get_vec3(EV_MAXS);

    let up_end = [oldorg[0], oldorg[1], oldorg[2] + STEPSIZE];
    let up_tr = sv_move(bsp, vm, oldorg, mins, maxs, up_end, MOVE_NORMAL, ent_idx);
    if !up_tr.startsolid {
        vm.edicts[ent_idx].set_vec3(EV_ORIGIN, up_tr.endpos);
        let _ = sv_fly_move(bsp, vm, ent_idx, dt, fx);
        let toporg = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
        let drop_end = [toporg[0], toporg[1], toporg[2] - STEPSIZE];
        let down_tr = sv_move(bsp, vm, toporg, mins, maxs, drop_end, MOVE_NORMAL, ent_idx);
        if down_tr.plane_normal[2] > 0.7 {
            let dist_step = (toporg[0] - oldorg[0]) * (toporg[0] - oldorg[0])
                + (toporg[1] - oldorg[1]) * (toporg[1] - oldorg[1]);
            let dist_flat = (downorg[0] - oldorg[0]) * (downorg[0] - oldorg[0])
                + (downorg[1] - oldorg[1]) * (downorg[1] - oldorg[1]);
            if dist_step > dist_flat {
                vm.edicts[ent_idx].set_vec3(EV_ORIGIN, down_tr.endpos);
                flags = flags | FL_ONGROUND;
                vm.edicts[ent_idx].set_f32(EV_FLAGS, flags as f32);
                link_edict_bounds(vm, ent_idx);
                return;
            }
        }
    }

    vm.edicts[ent_idx].set_vec3(EV_ORIGIN, downorg);
    vm.edicts[ent_idx].set_vec3(EV_VELOCITY, downvel);
    link_edict_bounds(vm, ent_idx);
}

fn check_water_level(bsp: &BspModel, vm: &mut ProgsVm, ent_idx: usize) {
    let org = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let mins = vm.edicts[ent_idx].get_vec3(EV_MINS);
    let feet = [org[0], org[1], org[2] + mins[2] + 1.0];
    let head = if bsp.submodels.is_empty() {
        0
    } else {
        bsp.submodels[0].headnode[0]
    };
    let cont = hull_point_contents(bsp, 0, head, feet);
    if cont == CONTENTS_WATER || cont == CONTENTS_SLIME || cont == CONTENTS_LAVA {
        vm.edicts[ent_idx].set_f32(EV_WATERTYPE, cont as f32);
        let mid = [org[0], org[1], org[2]];
        let eye = [org[0], org[1], org[2] + 22.0];
        let mut level: f32 = 1.0;
        let mc = hull_point_contents(bsp, 0, head, mid);
        if mc == CONTENTS_WATER || mc == CONTENTS_SLIME || mc == CONTENTS_LAVA {
            level = 2.0;
            let ec = hull_point_contents(bsp, 0, head, eye);
            if ec == CONTENTS_WATER || ec == CONTENTS_SLIME || ec == CONTENTS_LAVA {
                level = 3.0;
            }
        }
        vm.edicts[ent_idx].set_f32(EV_WATERLEVEL, level);
        let fl = (vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32) | FL_INWATER;
        vm.edicts[ent_idx].set_f32(EV_FLAGS, fl as f32);
    } else {
        vm.edicts[ent_idx].set_f32(EV_WATERLEVEL, 0.0);
        vm.edicts[ent_idx].set_f32(EV_WATERTYPE, CONTENTS_EMPTY as f32);
        let fl = (vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32) & !FL_INWATER;
        vm.edicts[ent_idx].set_f32(EV_FLAGS, fl as f32);
    }
}

// Authentic Quake SV_UserFriction + SV_Accelerate / SV_AirAccelerate + SV_WaterMove.
pub fn sv_client_think(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    cmd: &UserCmd,
    params: &PhysParams,
    dt: f32,
) {
    if ent_idx >= vm.edicts.len() || vm.edicts[ent_idx].free {
        return;
    }
    vm.edicts[ent_idx].set_vec3(EV_V_ANGLE, cmd.viewangles);
    vm.edicts[ent_idx].set_vec3(EV_ANGLES, [cmd.viewangles[0] * -0.333, cmd.viewangles[1], 0.0]);

    let movetype = vm.edicts[ent_idx].get_f32(EV_MOVETYPE) as i32;
    let (fwd, right, _up) = angle_vectors(cmd.viewangles);

    if movetype == MOVETYPE_NOCLIP {
        let mut vel = [0.0f32; 3];
        let mut i: usize = 0;
        while i < 3 {
            vel[i] = fwd[i] * cmd.forwardmove + right[i] * cmd.sidemove;
            i = i + 1;
        }
        vel[2] = vel[2] + cmd.upmove;
        vm.edicts[ent_idx].set_vec3(EV_VELOCITY, vel);
        return;
    }

    check_water_level(bsp, vm, ent_idx);
    let waterlevel = vm.edicts[ent_idx].get_f32(EV_WATERLEVEL);
    let mut vel = vm.edicts[ent_idx].get_vec3(EV_VELOCITY);
    let mut flags = vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32;

    if waterlevel >= 2.0 {
        // SV_WaterMove.
        let mut wishvel = [
            fwd[0] * cmd.forwardmove + right[0] * cmd.sidemove,
            fwd[1] * cmd.forwardmove + right[1] * cmd.sidemove,
            fwd[2] * cmd.forwardmove + right[2] * cmd.sidemove + cmd.upmove,
        ];
        if cmd.forwardmove == 0.0 && cmd.sidemove == 0.0 && cmd.upmove == 0.0 {
            wishvel[2] = wishvel[2] - 60.0;
        }
        let speed = vec3_length(vel);
        let newspeed = if speed > 0.0 {
            let ns = speed - dt * speed * params.friction;
            if ns < 0.0 { 0.0 } else { ns }
        } else {
            0.0
        };
        if speed > 0.0 {
            vel = vec3_scale(vel, newspeed / speed);
        }
        let wishspeed = vec3_length(wishvel).min(params.maxspeed) * 0.7;
        if wishspeed > 0.001 {
            let wishdir = vec3_scale(wishvel, 1.0 / vec3_length(wishvel));
            let addspeed = wishspeed - newspeed;
            if addspeed > 0.0 {
                let mut accelspeed = params.accelerate * wishspeed * dt;
                if accelspeed > addspeed {
                    accelspeed = addspeed;
                }
                vel = vec3_ma(vel, accelspeed, wishdir);
            }
        }
        vm.edicts[ent_idx].set_vec3(EV_VELOCITY, vel);
        return;
    }

    // Ground/Air movement.
    let mut flat_fwd = [fwd[0], fwd[1], 0.0];
    let flen = vec3_length(flat_fwd);
    if flen > 0.0001 {
        flat_fwd = vec3_scale(flat_fwd, 1.0 / flen);
    }
    let mut flat_right = [right[0], right[1], 0.0];
    let rlen = vec3_length(flat_right);
    if rlen > 0.0001 {
        flat_right = vec3_scale(flat_right, 1.0 / rlen);
    }

    let wishvel = [
        flat_fwd[0] * cmd.forwardmove + flat_right[0] * cmd.sidemove,
        flat_fwd[1] * cmd.forwardmove + flat_right[1] * cmd.sidemove,
        0.0,
    ];
    let mut wishspeed = vec3_length(wishvel);
    let wishdir = if wishspeed > 0.0001 {
        vec3_scale(wishvel, 1.0 / wishspeed)
    } else {
        [0.0, 0.0, 0.0]
    };
    if wishspeed > params.maxspeed {
        wishspeed = params.maxspeed;
    }

    let onground = (flags & FL_ONGROUND) != 0;
    if onground {
        // SV_UserFriction.
        let speed = (vel[0] * vel[0] + vel[1] * vel[1]).sqrt();
        if speed > 0.0 {
            let control = if speed < params.stopspeed {
                params.stopspeed
            } else {
                speed
            };
            let drop = control * params.friction * dt;
            let mut newspeed = speed - drop;
            if newspeed < 0.0 {
                newspeed = 0.0;
            }
            let ratio = newspeed / speed;
            vel[0] = vel[0] * ratio;
            vel[1] = vel[1] * ratio;
        }
        // SV_Accelerate.
        let currentspeed = vec3_dot(vel, wishdir);
        let addspeed = wishspeed - currentspeed;
        if addspeed > 0.0 {
            let mut accelspeed = params.accelerate * dt * wishspeed;
            if accelspeed > addspeed {
                accelspeed = addspeed;
            }
            vel = vec3_ma(vel, accelspeed, wishdir);
        }
        // Jump button (button2 or upmove > 0).
        let want_jump = (cmd.buttons & 2) != 0 || cmd.upmove > 0.0 || vm.edicts[ent_idx].get_f32(EV_BUTTON2) != 0.0;
        if want_jump && (flags & FL_JUMPRELEASED) != 0 {
            vel[2] = vel[2] + 270.0;
            flags = flags & !FL_ONGROUND;
            flags = flags & !FL_JUMPRELEASED;
            vm.edicts[ent_idx].set_f32(EV_FLAGS, flags as f32);
        } else if !want_jump {
            flags = flags | FL_JUMPRELEASED;
            vm.edicts[ent_idx].set_f32(EV_FLAGS, flags as f32);
        }
    } else {
        // SV_AirAccelerate (Quake bunny-hop cap of 30 u/s).
        let wishspd = if wishspeed > 30.0 { 30.0 } else { wishspeed };
        let currentspeed = vec3_dot(vel, wishdir);
        let addspeed = wishspd - currentspeed;
        if addspeed > 0.0 {
            let mut accelspeed = params.accelerate * wishspeed * dt;
            if accelspeed > addspeed {
                accelspeed = addspeed;
            }
            vel = vec3_ma(vel, accelspeed, wishdir);
        }
    }

    vm.edicts[ent_idx].set_vec3(EV_VELOCITY, vel);
}

fn sv_run_think(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    dt: f32,
    fx: &mut BuiltinEffects,
) -> bool {
    let thinktime = vm.edicts[ent_idx].get_f32(EV_NEXTTHINK);
    let sv_time = vm.get_global_f32(GL_TIME);
    if thinktime <= 0.0 || thinktime > sv_time + dt {
        return true;
    }
    let think_fn = vm.edicts[ent_idx].get_i32(EV_THINK) as usize;
    vm.edicts[ent_idx].set_f32(EV_NEXTTHINK, 0.0);
    if think_fn > 0 {
        vm.set_global_f32(GL_TIME, if thinktime < sv_time { sv_time } else { thinktime });
        vm.set_global_i32(GL_SELF, ent_idx as i32);
        vm.set_global_i32(GL_OTHER, 0);
        let _ = vm.execute_program_with_bsp(think_fn, fx, Some(bsp));
        vm.set_global_f32(GL_TIME, sv_time);
    }
    !vm.edicts[ent_idx].free
}

pub fn sv_physics(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    params: &PhysParams,
    dt: f32,
    fx: &mut BuiltinEffects,
) {
    vm.set_global_f32(GL_FRAMETIME, dt);

    let mut i: usize = 1;
    while i < vm.num_edicts {
        if vm.edicts[i].free {
            i = i + 1;
            continue;
        }
        let movetype = vm.edicts[i].get_f32(EV_MOVETYPE) as i32;

        if movetype == MOVETYPE_PUSH {
            let ltime = vm.edicts[i].get_f32(EV_LTIME);
            let thinktime = vm.edicts[i].get_f32(EV_NEXTTHINK);
            let movetime = if thinktime > 0.0 && thinktime < ltime + dt {
                let rem = thinktime - ltime;
                if rem < 0.0 { 0.0 } else { rem }
            } else {
                dt
            };
            let moved_ok = if movetime > 0.0 {
                sv_push_move(bsp, vm, i, movetime, fx)
            } else {
                true
            };
            if moved_ok && thinktime > 0.0 && vm.edicts[i].get_f32(EV_LTIME) >= thinktime {
                let think_fn = vm.edicts[i].get_i32(EV_THINK) as usize;
                vm.edicts[i].set_f32(EV_NEXTTHINK, 0.0);
                if think_fn > 0 {
                    vm.set_global_i32(GL_SELF, i as i32);
                    vm.set_global_i32(GL_OTHER, 0);
                    let _ = vm.execute_program_with_bsp(think_fn, fx, Some(bsp));
                }
            }
            i = i + 1;
            continue;
        }

        if !sv_run_think(bsp, vm, i, dt, fx) {
            i = i + 1;
            continue;
        }

        if movetype == MOVETYPE_NONE {
            i = i + 1;
            continue;
        }

        if movetype == MOVETYPE_NOCLIP {
            let org = vm.edicts[i].get_vec3(EV_ORIGIN);
            let vel = vm.edicts[i].get_vec3(EV_VELOCITY);
            let ang = vm.edicts[i].get_vec3(EV_ANGLES);
            let avel = vm.edicts[i].get_vec3(EV_AVELOCITY);
            vm.edicts[i].set_vec3(EV_ORIGIN, vec3_ma(org, dt, vel));
            vm.edicts[i].set_vec3(EV_ANGLES, vec3_ma(ang, dt, avel));
            link_edict_bounds(vm, i);
            i = i + 1;
            continue;
        }

        if movetype == MOVETYPE_WALK {
            check_water_level(bsp, vm, i);
            let flags = vm.edicts[i].get_f32(EV_FLAGS) as i32;
            let wl = vm.edicts[i].get_f32(EV_WATERLEVEL);
            if (flags & FL_ONGROUND) == 0 && wl < 2.0 {
                let mut vel = vm.edicts[i].get_vec3(EV_VELOCITY);
                vel[2] = vel[2] - params.gravity * dt;
                vm.edicts[i].set_vec3(EV_VELOCITY, vel);
            }
            // Clear onground before step; re-detect if floor still underneath.
            let cleared_fl = flags & !FL_ONGROUND;
            vm.edicts[i].set_f32(EV_FLAGS, cleared_fl as f32);
            sv_walk_move(bsp, vm, i, dt, fx);

            // Re-check floor contact 1 unit below.
            let org = vm.edicts[i].get_vec3(EV_ORIGIN);
            let mins = vm.edicts[i].get_vec3(EV_MINS);
            let maxs = vm.edicts[i].get_vec3(EV_MAXS);
            let vel = vm.edicts[i].get_vec3(EV_VELOCITY);
            if vel[2] <= 180.0 {
                let floor_tr = sv_move(
                    bsp,
                    vm,
                    org,
                    mins,
                    maxs,
                    [org[0], org[1], org[2] - 1.0],
                    MOVE_NORMAL,
                    i,
                );
                if floor_tr.fraction < 1.0 && floor_tr.plane_normal[2] > 0.7 {
                    let fl2 = (vm.edicts[i].get_f32(EV_FLAGS) as i32) | FL_ONGROUND;
                    vm.edicts[i].set_f32(EV_FLAGS, fl2 as f32);
                    vm.edicts[i].set_i32(EV_GROUNDENTITY, floor_tr.ent_idx);
                    if vel[2] < 0.0 {
                        vm.edicts[i].set_vec3(EV_VELOCITY, [vel[0], vel[1], 0.0]);
                    }
                }
            }
            sv_touch_triggers(bsp, vm, i, fx);
            i = i + 1;
            continue;
        }

        if movetype == MOVETYPE_STEP {
            let flags = vm.edicts[i].get_f32(EV_FLAGS) as i32;
            if (flags & (FL_ONGROUND | FL_FLY | FL_SWIM)) == 0 {
                let mut vel = vm.edicts[i].get_vec3(EV_VELOCITY);
                vel[2] = vel[2] - params.gravity * dt;
                vm.edicts[i].set_vec3(EV_VELOCITY, vel);
            }
            let _ = sv_fly_move(bsp, vm, i, dt, fx);
            sv_touch_triggers(bsp, vm, i, fx);
            i = i + 1;
            continue;
        }

        if movetype == MOVETYPE_TOSS
            || movetype == MOVETYPE_BOUNCE
            || movetype == MOVETYPE_FLY
            || movetype == MOVETYPE_FLYMISSILE
        {
            let flags = vm.edicts[i].get_f32(EV_FLAGS) as i32;
            if (flags & FL_ONGROUND) != 0 && movetype == MOVETYPE_TOSS {
                i = i + 1;
                continue;
            }
            let ang = vm.edicts[i].get_vec3(EV_ANGLES);
            let avel = vm.edicts[i].get_vec3(EV_AVELOCITY);
            vm.edicts[i].set_vec3(EV_ANGLES, vec3_ma(ang, dt, avel));

            let mut vel = vm.edicts[i].get_vec3(EV_VELOCITY);
            if movetype != MOVETYPE_FLY && movetype != MOVETYPE_FLYMISSILE {
                vel[2] = vel[2] - params.gravity * dt;
                vm.edicts[i].set_vec3(EV_VELOCITY, vel);
            }
            let org = vm.edicts[i].get_vec3(EV_ORIGIN);
            let mins = vm.edicts[i].get_vec3(EV_MINS);
            let maxs = vm.edicts[i].get_vec3(EV_MAXS);
            let end = vec3_ma(org, dt, vel);
            let mtype = if movetype == MOVETYPE_FLYMISSILE {
                MOVE_MISSILE
            } else {
                MOVE_NORMAL
            };
            let tr = sv_move(bsp, vm, org, mins, maxs, end, mtype, i);
            vm.edicts[i].set_vec3(EV_ORIGIN, tr.endpos);
            link_edict_bounds(vm, i);

            if tr.fraction < 1.0 {
                if movetype == MOVETYPE_BOUNCE {
                    let bounced = phys_clip_velocity(vel, tr.plane_normal, 1.5);
                    if tr.plane_normal[2] > 0.7 && bounced[2] < 60.0 {
                        let fl2 = (vm.edicts[i].get_f32(EV_FLAGS) as i32) | FL_ONGROUND;
                        vm.edicts[i].set_f32(EV_FLAGS, fl2 as f32);
                        vm.edicts[i].set_vec3(EV_VELOCITY, [0.0, 0.0, 0.0]);
                        vm.edicts[i].set_vec3(EV_AVELOCITY, [0.0, 0.0, 0.0]);
                    } else {
                        vm.edicts[i].set_vec3(EV_VELOCITY, bounced);
                    }
                } else {
                    vm.edicts[i].set_vec3(EV_VELOCITY, [0.0, 0.0, 0.0]);
                    vm.edicts[i].set_vec3(EV_AVELOCITY, [0.0, 0.0, 0.0]);
                    if tr.plane_normal[2] > 0.7 {
                        let fl2 = (vm.edicts[i].get_f32(EV_FLAGS) as i32) | FL_ONGROUND;
                        vm.edicts[i].set_f32(EV_FLAGS, fl2 as f32);
                        vm.edicts[i].set_i32(EV_GROUNDENTITY, tr.ent_idx);
                    }
                }
                call_impact(bsp, vm, i, tr.ent_idx as usize, fx);
            }
            sv_touch_triggers(bsp, vm, i, fx);
        }

        i = i + 1;
    }
}

// Authentic WinQuake SV_PushMove: carries standing riders and overlapping entities,
// reverting and invoking EV_BLOCKED if a pushed entity becomes stuck in solid.
fn sv_push_move(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    pusher: usize,
    movetime: f32,
    fx: &mut BuiltinEffects,
) -> bool {
    let vel = vm.edicts[pusher].get_vec3(EV_VELOCITY);
    let ltime = vm.edicts[pusher].get_f32(EV_LTIME);
    if vel[0] == 0.0 && vel[1] == 0.0 && vel[2] == 0.0 {
        vm.edicts[pusher].set_f32(EV_LTIME, ltime + movetime);
        return true;
    }

    let delta = vec3_scale(vel, movetime);
    let old_org = vm.edicts[pusher].get_vec3(EV_ORIGIN);
    let p_mins = vm.edicts[pusher].get_vec3(EV_MINS);
    let p_maxs = vm.edicts[pusher].get_vec3(EV_MAXS);
    let new_org = vec3_add(old_org, delta);
    let p_absmin = [
        new_org[0] + p_mins[0] - 1.0,
        new_org[1] + p_mins[1] - 1.0,
        new_org[2] + p_mins[2] - 1.0,
    ];
    let p_absmax = [
        new_org[0] + p_maxs[0] + 1.0,
        new_org[1] + p_maxs[1] + 1.0,
        new_org[2] + p_maxs[2] + 1.0,
    ];

    // Move pusher to destination first and link its new bounds.
    vm.edicts[pusher].set_vec3(EV_ORIGIN, new_org);
    link_edict_bounds(vm, pusher);

    let mut pushed_ids: Vec<usize> = Vec::new();
    let mut pushed_orgs: Vec<[f32; 3]> = Vec::new();
    let mut blocker: Option<usize> = None;

    let mut e: usize = 1;
    while e < vm.num_edicts {
        if e == pusher || vm.edicts[e].free {
            e = e + 1;
            continue;
        }
        let mt = vm.edicts[e].get_f32(EV_MOVETYPE) as i32;
        if mt == MOVETYPE_PUSH || mt == MOVETYPE_NONE || mt == MOVETYPE_NOCLIP {
            e = e + 1;
            continue;
        }
        let fl = vm.edicts[e].get_f32(EV_FLAGS) as i32;
        let standing_on = (fl & FL_ONGROUND) != 0
            && vm.edicts[e].get_i32(EV_GROUNDENTITY) == (pusher as i32);
        let e_amin = vm.edicts[e].get_vec3(EV_ABSMIN);
        let e_amax = vm.edicts[e].get_vec3(EV_ABSMAX);
        let overlapping = e_amin[0] <= p_absmax[0]
            && e_amax[0] >= p_absmin[0]
            && e_amin[1] <= p_absmax[1]
            && e_amax[1] >= p_absmin[1]
            && e_amin[2] <= p_absmax[2]
            && e_amax[2] >= p_absmin[2];

        if standing_on || overlapping {
            let e_old = vm.edicts[e].get_vec3(EV_ORIGIN);
            let e_new = vec3_add(e_old, delta);
            let e_mins = vm.edicts[e].get_vec3(EV_MINS);
            let e_maxs = vm.edicts[e].get_vec3(EV_MAXS);
            pushed_ids.push(e);
            pushed_orgs.push(e_old);
            vm.edicts[e].set_vec3(EV_ORIGIN, e_new);
            link_edict_bounds(vm, e);

            // Check if pushing crushed the entity into solid geometry (world or another brush).
            let test_tr = sv_move(bsp, vm, e_new, e_mins, e_maxs, e_new, MOVE_NORMAL, e);
            if test_tr.startsolid {
                blocker = Some(e);
                break;
            }
        }
        e = e + 1;
    }

    if let Some(blk) = blocker {
        // Revert pusher and all moved riders, then invoke pusher.blocked(other = blocker).
        vm.edicts[pusher].set_vec3(EV_ORIGIN, old_org);
        link_edict_bounds(vm, pusher);
        let mut k: usize = 0;
        while k < pushed_ids.len() {
            let eid = pushed_ids[k];
            vm.edicts[eid].set_vec3(EV_ORIGIN, pushed_orgs[k]);
            link_edict_bounds(vm, eid);
            k = k + 1;
        }
        let blocked_fn = vm.edicts[pusher].get_i32(EV_BLOCKED) as usize;
        if blocked_fn > 0 {
            let old_self = vm.get_global_i32(GL_SELF);
            let old_other = vm.get_global_i32(GL_OTHER);
            vm.set_global_i32(GL_SELF, pusher as i32);
            vm.set_global_i32(GL_OTHER, blk as i32);
            let _ = vm.execute_program_with_bsp(blocked_fn, fx, Some(bsp));
            vm.set_global_i32(GL_SELF, old_self);
            vm.set_global_i32(GL_OTHER, old_other);
        }
        return false;
    }

    vm.edicts[pusher].set_f32(EV_LTIME, ltime + movetime);
    true
}

// Authentic WinQuake SV_CheckBottom (sv_move.c): verifies monster footing on solid ground.
pub fn sv_check_bottom(bsp: &BspModel, vm: &ProgsVm, ent_idx: usize) -> bool {
    if ent_idx >= vm.edicts.len() || vm.edicts[ent_idx].free {
        return false;
    }
    let org = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let mins = vm.edicts[ent_idx].get_vec3(EV_MINS);
    let maxs = vm.edicts[ent_idx].get_vec3(EV_MAXS);
    let bmins = vec3_add(org, mins);
    let bmaxs = vec3_add(org, maxs);

    let head = if bsp.submodels.is_empty() {
        0
    } else {
        bsp.submodels[0].headnode[0]
    };

    // Fast path: if all 4 bottom corners are in solid 1 unit below feet, footing is solid.
    let mut all_solid = true;
    let corners_x = [bmins[0], bmaxs[0]];
    let corners_y = [bmins[1], bmaxs[1]];
    let check_z = bmins[2] - 1.0;
    let mut ix: usize = 0;
    while ix < 2 {
        let mut iy: usize = 0;
        while iy < 2 {
            if hull_point_contents(bsp, 0, head, [corners_x[ix], corners_y[iy], check_z])
                != CONTENTS_SOLID
            {
                all_solid = false;
                break;
            }
            iy = iy + 1;
        }
        if !all_solid {
            break;
        }
        ix = ix + 1;
    }
    if all_solid {
        return true;
    }

    // Full path: trace center and 4 corners down by 2 * STEPSIZE.
    let mid_x = (bmins[0] + bmaxs[0]) * 0.5;
    let mid_y = (bmins[1] + bmaxs[1]) * 0.5;
    let start_z = bmins[2] + 1.0;
    let stop_z = bmins[2] - 2.0 * STEPSIZE;
    let mid_tr = sv_move(
        bsp,
        vm,
        [mid_x, mid_y, start_z],
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [mid_x, mid_y, stop_z],
        MOVE_NOMONSTERS,
        ent_idx,
    );
    if mid_tr.fraction == 1.0 {
        return false;
    }
    let mid_floor = mid_tr.endpos[2];

    ix = 0;
    while ix < 2 {
        let mut iy: usize = 0;
        while iy < 2 {
            let ctr = sv_move(
                bsp,
                vm,
                [corners_x[ix], corners_y[iy], start_z],
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [corners_x[ix], corners_y[iy], stop_z],
                MOVE_NOMONSTERS,
                ent_idx,
            );
            if ctr.fraction == 1.0 || mid_floor - ctr.endpos[2] > STEPSIZE {
                return false;
            }
            iy = iy + 1;
        }
        ix = ix + 1;
    }
    true
}

// Authentic WinQuake SV_movestep (sv_move.c): ground stair-stepping, ledge guard,
// and swimming/flying vertical pursuit.
pub fn sv_movestep(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    step_xy: [f32; 2],
    relink: bool,
    fx: &mut BuiltinEffects,
) -> bool {
    if ent_idx >= vm.edicts.len() || vm.edicts[ent_idx].free {
        return false;
    }
    let oldorg = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let mins = vm.edicts[ent_idx].get_vec3(EV_MINS);
    let maxs = vm.edicts[ent_idx].get_vec3(EV_MAXS);
    let mut flags = vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32;

    // Flying and swimming monsters move freely in 3D toward enemy height.
    if (flags & (FL_SWIM | FL_FLY)) != 0 {
        let enemy = vm.edicts[ent_idx].get_i32(EV_ENEMY) as usize;
        let mut attempt: usize = 0;
        while attempt < 2 {
            let mut neworg = [oldorg[0] + step_xy[0], oldorg[1] + step_xy[1], oldorg[2]];
            if attempt == 0 && enemy > 0 && enemy < vm.num_edicts && !vm.edicts[enemy].free {
                let dz = oldorg[2] - vm.edicts[enemy].get_vec3(EV_ORIGIN)[2];
                if dz > 40.0 {
                    neworg[2] = neworg[2] - 8.0;
                } else if dz < 30.0 {
                    neworg[2] = neworg[2] + 8.0;
                }
            }
            let tr = sv_move(bsp, vm, oldorg, mins, maxs, neworg, MOVE_NORMAL, ent_idx);
            if tr.fraction == 1.0 && !tr.startsolid {
                if (flags & FL_SWIM) != 0 {
                    let head = if bsp.submodels.is_empty() {
                        0
                    } else {
                        bsp.submodels[0].headnode[0]
                    };
                    if hull_point_contents(bsp, 0, head, tr.endpos) == CONTENTS_EMPTY {
                        return false;
                    }
                }
                vm.edicts[ent_idx].set_vec3(EV_ORIGIN, tr.endpos);
                link_edict_bounds(vm, ent_idx);
                if relink {
                    sv_touch_triggers(bsp, vm, ent_idx, fx);
                }
                return true;
            }
            if enemy == 0 {
                break;
            }
            attempt = attempt + 1;
        }
        return false;
    }

    // Ground monsters: step up by STEPSIZE, then trace down by 2 * STEPSIZE.
    let step_start = [oldorg[0] + step_xy[0], oldorg[1] + step_xy[1], oldorg[2] + STEPSIZE];
    let step_end = [step_start[0], step_start[1], oldorg[2] - STEPSIZE];
    let mut tr = sv_move(bsp, vm, step_start, mins, maxs, step_end, MOVE_NORMAL, ent_idx);
    if tr.allsolid {
        return false;
    }
    if tr.startsolid {
        let flat_start = [step_start[0], step_start[1], oldorg[2]];
        tr = sv_move(bsp, vm, flat_start, mins, maxs, step_end, MOVE_NORMAL, ent_idx);
        if tr.allsolid || tr.startsolid {
            return false;
        }
    }
    if tr.fraction == 1.0 {
        if (flags & FL_PARTIALGROUND) != 0 {
            vm.edicts[ent_idx].set_vec3(
                EV_ORIGIN,
                [oldorg[0] + step_xy[0], oldorg[1] + step_xy[1], oldorg[2]],
            );
            flags = flags & !FL_ONGROUND;
            vm.edicts[ent_idx].set_f32(EV_FLAGS, flags as f32);
            link_edict_bounds(vm, ent_idx);
            if relink {
                sv_touch_triggers(bsp, vm, ent_idx, fx);
            }
            return true;
        }
        return false;
    }

    vm.edicts[ent_idx].set_vec3(EV_ORIGIN, tr.endpos);
    if !sv_check_bottom(bsp, vm, ent_idx) {
        if (flags & FL_PARTIALGROUND) != 0 {
            link_edict_bounds(vm, ent_idx);
            if relink {
                sv_touch_triggers(bsp, vm, ent_idx, fx);
            }
            return true;
        }
        vm.edicts[ent_idx].set_vec3(EV_ORIGIN, oldorg);
        return false;
    }

    if (flags & FL_PARTIALGROUND) != 0 {
        flags = flags & !FL_PARTIALGROUND;
    }
    flags = flags | FL_ONGROUND;
    vm.edicts[ent_idx].set_f32(EV_FLAGS, flags as f32);
    vm.edicts[ent_idx].set_i32(EV_GROUNDENTITY, tr.ent_idx);
    link_edict_bounds(vm, ent_idx);
    if relink {
        sv_touch_triggers(bsp, vm, ent_idx, fx);
    }
    true
}

fn sv_change_yaw_internal(vm: &mut ProgsVm, ent_idx: usize) {
    let mut angles = vm.edicts[ent_idx].get_vec3(EV_ANGLES);
    let current = anglemod(angles[1]);
    let ideal = vm.edicts[ent_idx].get_f32(EV_IDEAL_YAW);
    let mut speed = vm.edicts[ent_idx].get_f32(EV_YAW_SPEED);
    if speed <= 0.0 {
        speed = 20.0;
    }
    let mut move_delta = ideal - current;
    if ideal > current {
        if move_delta >= 180.0 {
            move_delta = move_delta - 360.0;
        }
    } else if move_delta <= -180.0 {
        move_delta = move_delta + 360.0;
    }
    if move_delta > 0.0 {
        if move_delta > speed {
            move_delta = speed;
        }
    } else if move_delta < -speed {
        move_delta = -speed;
    }
    angles[1] = anglemod(current + move_delta);
    vm.edicts[ent_idx].set_vec3(EV_ANGLES, angles);
}

pub fn sv_step_direction(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    yaw_deg: f32,
    dist: f32,
    fx: &mut BuiltinEffects,
) -> bool {
    vm.edicts[ent_idx].set_f32(EV_IDEAL_YAW, yaw_deg);
    sv_change_yaw_internal(vm, ent_idx);
    let rad = yaw_deg * DEG2RAD;
    let step_xy = [rad.cos() * dist, rad.sin() * dist];
    let oldorg = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    if sv_movestep(bsp, vm, ent_idx, step_xy, false, fx) {
        let cur_yaw = vm.edicts[ent_idx].get_vec3(EV_ANGLES)[1];
        let mut delta = cur_yaw - yaw_deg;
        if delta > 180.0 {
            delta = delta - 360.0;
        } else if delta < -180.0 {
            delta = delta + 360.0;
        }
        if delta > 45.0 || delta < -45.0 {
            vm.edicts[ent_idx].set_vec3(EV_ORIGIN, oldorg);
        }
        link_edict_bounds(vm, ent_idx);
        sv_touch_triggers(bsp, vm, ent_idx, fx);
        return true;
    }
    link_edict_bounds(vm, ent_idx);
    false
}

fn sv_close_enough(vm: &ProgsVm, ent: usize, goal: usize, dist: f32) -> bool {
    let e_min = vm.edicts[ent].get_vec3(EV_ABSMIN);
    let e_max = vm.edicts[ent].get_vec3(EV_ABSMAX);
    let g_min = vm.edicts[goal].get_vec3(EV_ABSMIN);
    let g_max = vm.edicts[goal].get_vec3(EV_ABSMAX);
    let mut axis: usize = 0;
    while axis < 3 {
        if g_min[axis] > e_max[axis] + dist {
            return false;
        }
        if g_max[axis] < e_min[axis] - dist {
            return false;
        }
        axis = axis + 1;
    }
    true
}

fn sv_new_chase_dir(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    goal_idx: usize,
    dist: f32,
    fx: &mut BuiltinEffects,
) {
    let olddir = anglemod((((vm.edicts[ent_idx].get_f32(EV_IDEAL_YAW) / 45.0) as i32) * 45) as f32);
    let turnaround = anglemod(olddir - 180.0);
    let eorg = vm.edicts[ent_idx].get_vec3(EV_ORIGIN);
    let gorg = vm.edicts[goal_idx].get_vec3(EV_ORIGIN);
    let deltax = gorg[0] - eorg[0];
    let deltay = gorg[1] - eorg[1];

    let d1 = if deltax > 10.0 {
        0.0f32
    } else if deltax < -10.0 {
        180.0
    } else {
        -1.0
    };
    let d2 = if deltay < -10.0 {
        270.0f32
    } else if deltay > 10.0 {
        90.0
    } else {
        -1.0
    };

    // Try direct diagonal first.
    if d1 >= 0.0 && d2 >= 0.0 {
        let diag = if d1 == 0.0 {
            if d2 == 90.0 { 45.0 } else { 315.0 }
        } else if d2 == 90.0 {
            135.0
        } else {
            225.0
        };
        if diag != turnaround && sv_step_direction(bsp, vm, ent_idx, diag, dist, fx) {
            return;
        }
    }

    // Try primary & secondary cardinal directions.
    let (first_d, second_d) = if deltay.abs() > deltax.abs() {
        (d2, d1)
    } else {
        (d1, d2)
    };
    if first_d >= 0.0 && first_d != turnaround && sv_step_direction(bsp, vm, ent_idx, first_d, dist, fx) {
        return;
    }
    if second_d >= 0.0 && second_d != turnaround && sv_step_direction(bsp, vm, ent_idx, second_d, dist, fx) {
        return;
    }
    if olddir >= 0.0 && sv_step_direction(bsp, vm, ent_idx, olddir, dist, fx) {
        return;
    }

    // Sweep 45-degree compass increments around obstacle.
    let mut tdir: f32 = 0.0;
    while tdir <= 315.0 {
        if tdir != turnaround && sv_step_direction(bsp, vm, ent_idx, tdir, dist, fx) {
            return;
        }
        tdir = tdir + 45.0;
    }
    if turnaround >= 0.0 && sv_step_direction(bsp, vm, ent_idx, turnaround, dist, fx) {
        return;
    }
    vm.edicts[ent_idx].set_f32(EV_IDEAL_YAW, olddir);
    if !sv_check_bottom(bsp, vm, ent_idx) {
        let fl = (vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32) | FL_PARTIALGROUND;
        vm.edicts[ent_idx].set_f32(EV_FLAGS, fl as f32);
    }
}

// Authentic WinQuake SV_MoveToGoal (sv_move.c).
pub fn sv_move_to_goal(
    bsp: &BspModel,
    vm: &mut ProgsVm,
    ent_idx: usize,
    dist: f32,
    fx: &mut BuiltinEffects,
) {
    if ent_idx >= vm.edicts.len() || vm.edicts[ent_idx].free {
        return;
    }
    let flags = vm.edicts[ent_idx].get_f32(EV_FLAGS) as i32;
    if (flags & (FL_ONGROUND | FL_FLY | FL_SWIM)) == 0 {
        return;
    }
    let enemy = vm.edicts[ent_idx].get_i32(EV_ENEMY) as usize;
    if enemy > 0 && enemy < vm.num_edicts && !vm.edicts[enemy].free && sv_close_enough(vm, ent_idx, enemy, dist) {
        return;
    }
    let goal = vm.edicts[ent_idx].get_i32(EV_GOALENTITY) as usize;
    let ideal = vm.edicts[ent_idx].get_f32(EV_IDEAL_YAW);
    let rand_turn = (fx.next_random() * 4.0) as i32 == 0;
    if rand_turn || !sv_step_direction(bsp, vm, ent_idx, ideal, dist, fx) {
        if goal > 0 && goal < vm.num_edicts && !vm.edicts[goal].free {
            sv_new_chase_dir(bsp, vm, ent_idx, goal, dist, fx);
        } else if enemy > 0 && enemy < vm.num_edicts && !vm.edicts[enemy].free {
            sv_new_chase_dir(bsp, vm, ent_idx, enemy, dist, fx);
        }
    }
}

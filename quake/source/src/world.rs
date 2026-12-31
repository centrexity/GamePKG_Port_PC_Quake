// Integrated Quake Server (sv) + Client (cl) world state, model precache,
// protocol v15 parser, .dem playback, and status bar / HUD rendering
// (sv_main.c, cl_main.c, cl_parse.c, sbar.c).

use crate::bsp::{BspModel, CONTENTS_EMPTY, CONTENTS_LAVA, CONTENTS_SLIME, CONTENTS_WATER};
use crate::console::Console;
use crate::cvar::CvarRegistry;
use crate::mdl::MdlModel;
use crate::pak::PakFilesystem;
use crate::physics::{
    hull_point_contents, link_edict_bounds, sv_client_think, sv_physics, PhysParams, UserCmd,
    FL_CLIENT, FL_JUMPRELEASED, MOVETYPE_WALK, SOLID_SLIDEBOX,
};
use crate::progs::{
    BuiltinEffects, ProgsVm, EV_AMMO_CELLS, EV_AMMO_NAILS, EV_AMMO_ROCKETS, EV_AMMO_SHELLS,
    EV_ANGLES, EV_ARMORVALUE, EV_BUTTON0, EV_BUTTON2, EV_CLASSNAME, EV_CURRENTAMMO, EV_EFFECTS,
    EV_FIXANGLE, EV_FLAGS, EV_FRAME, EV_FRAGS, EV_HEALTH, EV_IMPULSE, EV_ITEMS, EV_MAXS,
    EV_MAX_HEALTH, EV_MINS, EV_MODEL, EV_MODELINDEX, EV_MOVETYPE, EV_ORIGIN, EV_PUNCHANGLE,
    EV_SKIN, EV_SOLID, EV_TAKEDAMAGE, EV_VELOCITY, EV_VIEW_OFS, EV_V_ANGLE, EV_WEAPON,
    EV_WEAPONFRAME, EV_WEAPONMODEL, GL_CLIENTCONNECT, GL_FOUND_SECRETS, GL_FRAMETIME,
    GL_KILLED_MONSTERS, GL_MAPNAME, GL_PARM1, GL_PLAYERPOSTTHINK, GL_PLAYERPRETHINK,
    GL_PUTCLIENTINSERVER, GL_SELF, GL_SETCHANGEPARMS, GL_SETNEWPARMS, GL_STARTFRAME, GL_TIME,
    GL_TOTAL_MONSTERS, GL_TOTAL_SECRETS,
};
use crate::protocol::{
    read_baseline, ClientEntity, DemoPlayer, EntityBaseline, MsgReader, DEFAULT_VIEWHEIGHT,
    IT_ARMOR1, IT_ARMOR2, IT_ARMOR3, IT_AXE, IT_GRENADE_LAUNCHER, IT_KEY1, IT_KEY2, IT_LIGHTNING,
    IT_NAILGUN, IT_ROCKET_LAUNCHER, IT_SHOTGUN, IT_SUPER_NAILGUN, IT_SUPER_SHOTGUN, MAX_CL_STATS,
    PROTOCOL_VERSION, SND_ATTENUATION, SND_VOLUME, STAT_ACTIVEWEAPON, STAT_AMMO, STAT_ARMOR,
    STAT_CELLS, STAT_FRAGS, STAT_HEALTH, STAT_MONSTERS, STAT_NAILS, STAT_ROCKETS, STAT_SECRETS,
    STAT_SHELLS, STAT_TOTALMONSTERS, STAT_TOTALSECRETS, STAT_WEAPON, STAT_WEAPONFRAME, SU_ARMOR,
    SU_IDEALPITCH, SU_INWATER, SU_ONGROUND, SU_PUNCH1, SU_PUNCH2, SU_PUNCH3, SU_VELOCITY1,
    SU_VELOCITY2, SU_VELOCITY3, SU_VIEWHEIGHT, SU_WEAPON, SU_WEAPONFRAME, SVC_CDTRACK,
    SVC_CENTERPRINT, SVC_CLIENTDATA, SVC_CUTSCENE, SVC_DAMAGE, SVC_DISCONNECT, SVC_FINALE,
    SVC_FOUNDSECRET, SVC_INTERMISSION, SVC_KILLEDMONSTER, SVC_LIGHTSTYLE, SVC_NOP, SVC_PARTICLE,
    SVC_PRINT, SVC_SELLSCREEN, SVC_SERVERINFO, SVC_SETANGLE, SVC_SETPAUSE, SVC_SETVIEW,
    SVC_SIGNONNUM, SVC_SOUND, SVC_SPAWNBASELINE, SVC_SPAWNSTATIC, SVC_SPAWNSTATICSOUND,
    SVC_STOPSOUND, SVC_STUFFTEXT, SVC_TEMP_ENTITY, SVC_TIME, SVC_UPDATECOLORS, SVC_UPDATEFRAGS,
    SVC_UPDATENAME, SVC_UPDATESTAT, SVC_VERSION, TE_BEAM, TE_EXPLOSION, TE_EXPLOSION2, TE_GUNSHOT,
    TE_KNIGHTSPIKE, TE_LAVASPLASH, TE_LIGHTNING1, TE_LIGHTNING2, TE_LIGHTNING3, TE_SPIKE,
    TE_SUPERSPIKE, TE_TAREXPLOSION, TE_TELEPORT, TE_WIZSPIKE, U_ANGLE1, U_ANGLE2, U_ANGLE3,
    U_COLORMAP, U_EFFECTS, U_FRAME, U_LONGENTITY, U_MODEL, U_MOREBITS, U_NOLERP, U_ORIGIN1,
    U_ORIGIN2, U_ORIGIN3, U_SIGNAL, U_SKIN,
};
use crate::qmath::{clamp_f32, clamp_i32, format_i32, vec3_add, vec3_ma};
use crate::render::{
    render_beams, render_bsp_submodel, render_bsp_world_with_pvs, render_mdl_entity_with_depth,
    render_mdl_entity_with_scratch, render_particles, render_spr_entity, sample_light_point,
    sphere_in_frustum, Beam, CameraView, DLight, LightStyleTable, MdlScratch, Particle,
    RenderStats, MAX_LIGHTSTYLES,
};
use crate::spr::SprModel;
use crate::video::{PaletteShift, Video, BASE_H, BASE_W};
use crate::wad::GfxCache;

pub const MAX_CL_ENTITIES: usize = 600;
pub const MAX_MODELS: usize = 256;
pub const MAX_SOUNDS: usize = 256;

pub const EF_BRIGHTFIELD: u8 = 1;
pub const EF_MUZZLEFLASH: u8 = 2;
pub const EF_BRIGHTLIGHT: u8 = 4;
pub const EF_DIMLIGHT: u8 = 8;

pub enum CachedModel {
    EMPTY,
    BSP_WORLD,
    BSP_SUBMODEL(usize),
    MDL(MdlModel),
    SPR(SprModel),
}

pub struct ModelCache {
    pub names: Vec<String>,
    pub models: Vec<CachedModel>,
}

impl ModelCache {
    pub fn new() -> ModelCache {
        let mut names = Vec::new();
        let mut models = Vec::new();
        names.push(String::new());
        models.push(CachedModel::EMPTY);
        ModelCache {
            names: names,
            models: models,
        }
    }

    pub fn clear(&mut self) {
        self.names.clear();
        self.models.clear();
        self.names.push(String::new());
        self.models.push(CachedModel::EMPTY);
    }

    pub fn precache(&mut self, name: &str, pak: &PakFilesystem) -> usize {
        let mut i: usize = 1;
        while i < self.names.len() {
            if self.names[i] == name {
                return i;
            }
            i = i + 1;
        }
        if self.names.len() >= MAX_MODELS {
            return 0;
        }
        let idx = self.names.len();
        self.names.push(String::from(name));

        let nb = name.as_bytes();
        if !nb.is_empty() && nb[0] == b'*' {
            let mut sub: usize = 0;
            let mut k: usize = 1;
            while k < nb.len() && nb[k] >= b'0' && nb[k] <= b'9' {
                sub = sub * 10 + ((nb[k] - b'0') as usize);
                k = k + 1;
            }
            self.models.push(CachedModel::BSP_SUBMODEL(sub));
            return idx;
        }

        if idx == 1 && ends_with_ascii_ci(name, ".bsp") {
            self.models.push(CachedModel::BSP_WORLD);
            return idx;
        }

        if let Some(bytes) = pak.find_file(name) {
            if ends_with_ascii_ci(name, ".mdl") {
                if let Ok(mdl) = MdlModel::parse(name, bytes) {
                    self.models.push(CachedModel::MDL(mdl));
                    return idx;
                }
            } else if ends_with_ascii_ci(name, ".spr") {
                if let Ok(spr) = SprModel::parse(name, bytes) {
                    self.models.push(CachedModel::SPR(spr));
                    return idx;
                }
            }
        }

        self.models.push(CachedModel::EMPTY);
        idx
    }
}

pub struct PendingSoundTrigger {
    pub ent_idx: usize,
    pub channel: i32,
    pub sample: String,
    pub volume: f32,
    pub attenuation: f32,
    pub origin: [f32; 3],
    pub is_ambient: bool,
}

pub struct QuakeWorld {
    pub map_name: String,
    pub level_title: String,
    pub server_active: bool,
    pub client_active: bool,
    pub paused: bool,
    pub sv_time: f32,
    pub cl_time: f32,
    pub cl_mtime: [f32; 2],
    pub world_bsp: Option<BspModel>,
    pub vm: ProgsVm,
    pub fx: BuiltinEffects,
    pub models: ModelCache,
    pub sound_precache: Vec<String>,
    pub entities: Vec<ClientEntity>,
    pub static_entities: Vec<EntityBaseline>,
    pub viewentity: usize,
    pub viewangles: [f32; 3],
    pub viewheight: f32,
    pub punchangle: [f32; 3],
    pub stats: [i32; MAX_CL_STATS],
    pub items: u32,
    pub onground: bool,
    pub inwater: bool,
    pub lightstyles: LightStyleTable,
    pub dlights: Vec<DLight>,
    pub particles: Vec<Particle>,
    pub centerprint_text: String,
    pub centerprint_until: f32,
    pub damage_flash: f32,
    pub bonus_flash: f32,
    pub demo: DemoPlayer,
    pub signon: u8,
    pub pending_sounds: Vec<PendingSoundTrigger>,
    pub pending_stuffed_cmds: Vec<String>,
    pub last_render_stats: RenderStats,
    pub drawn_faces_scratch: Vec<u8>,
    pub mdl_scratch: MdlScratch,
    pub frame_dlights: Vec<DLight>,
    pub beams: Vec<Beam>,
    pub saved_parms: [f32; 16],
    pub has_saved_parms: bool,
    pub draw_viewmodel: bool,
    pub synced_fx_models: usize,
    pub synced_fx_sounds: usize,
    pub widescreen_aspect: bool,
    pub synced_cvar_gen: u64,
    pub pvs_scratch: Vec<u8>,
    pub demo_pkt_scratch: Option<Vec<u8>>,
}

impl QuakeWorld {
    pub fn new() -> QuakeWorld {
        let mut entities = Vec::with_capacity(MAX_CL_ENTITIES);
        let mut i: usize = 0;
        while i < MAX_CL_ENTITIES {
            entities.push(ClientEntity::zero());
            i = i + 1;
        }
        let mut stats = [0i32; MAX_CL_STATS];
        stats[STAT_HEALTH] = 100;
        stats[STAT_AMMO] = 25;
        stats[STAT_SHELLS] = 25;
        stats[STAT_ACTIVEWEAPON] = IT_SHOTGUN as i32;

        let mut sound_precache = Vec::new();
        sound_precache.push(String::new());

        QuakeWorld {
            map_name: String::new(),
            level_title: String::new(),
            server_active: false,
            client_active: false,
            paused: false,
            sv_time: 0.0,
            cl_time: 0.0,
            cl_mtime: [0.0, 0.0],
            world_bsp: None,
            vm: ProgsVm::empty(),
            fx: BuiltinEffects::new(),
            models: ModelCache::new(),
            sound_precache: sound_precache,
            entities: entities,
            static_entities: Vec::new(),
            viewentity: 1,
            viewangles: [0.0, 0.0, 0.0],
            viewheight: DEFAULT_VIEWHEIGHT as f32,
            punchangle: [0.0, 0.0, 0.0],
            stats: stats,
            items: IT_SHOTGUN | IT_AXE,
            onground: true,
            inwater: false,
            lightstyles: LightStyleTable::new(),
            dlights: Vec::new(),
            particles: Vec::new(),
            centerprint_text: String::new(),
            centerprint_until: 0.0,
            damage_flash: 0.0,
            bonus_flash: 0.0,
            demo: DemoPlayer::empty(),
            signon: 0,
            pending_sounds: Vec::new(),
            pending_stuffed_cmds: Vec::new(),
            last_render_stats: RenderStats::zero(),
            drawn_faces_scratch: Vec::new(),
            mdl_scratch: MdlScratch::new(),
            frame_dlights: Vec::new(),
            beams: Vec::new(),
            saved_parms: [0.0; 16],
            has_saved_parms: false,
            draw_viewmodel: true,
            synced_fx_models: 0,
            synced_fx_sounds: 0,
            widescreen_aspect: false,
            synced_cvar_gen: 0,
            pvs_scratch: Vec::new(),
            demo_pkt_scratch: Some(Vec::new()),
        }
    }

    pub fn disconnect(&mut self) {
        self.server_active = false;
        self.client_active = false;
        self.demo.active = false;
        self.demo.finished = false;
        self.signon = 0;
        self.dlights.clear();
        self.frame_dlights.clear();
        self.particles.clear();
        self.beams.clear();
        self.static_entities.clear();
        let mut i: usize = 0;
        while i < self.entities.len() {
            self.entities[i].active = false;
            i = i + 1;
        }
    }

    pub fn spawn_server(
        &mut self,
        map_name: &str,
        pak: &PakFilesystem,
        cvars: &CvarRegistry,
        con: &mut Console,
    ) -> bool {
        self.disconnect();
        let mut bsp_path = String::from("maps/");
        bsp_path.push_str(map_name);
        if !ends_with_ascii_ci(map_name, ".bsp") {
            bsp_path.push_str(".bsp");
        }

        let bsp_bytes = match pak.find_file(&bsp_path) {
            Some(b) => b,
            None => {
                let mut msg = String::from("Couldn't spawn server: missing ");
                msg.push_str(&bsp_path);
                con.println(&msg, self.cl_time);
                return false;
            }
        };

        let bsp = match BspModel::parse(&bsp_path, bsp_bytes) {
            Ok(m) => m,
            Err(_) => {
                con.println("Couldn't parse BSP v29 map", self.cl_time);
                return false;
            }
        };

        self.models.clear();
        self.sound_precache.clear();
        self.sound_precache.push(String::new());
        let _ = self.models.precache(&bsp_path, pak);

        // Precache brush submodels *1..*N.
        let mut sm: usize = 1;
        while sm < bsp.submodels.len() {
            let mut sname = String::from("*");
            sname.push_str(&format_i32(sm as i32));
            let _ = self.models.precache(&sname, pak);
            sm = sm + 1;
        }

        // Load progs.dat if available in PAK; otherwise use a clean default VM.
        if let Some(progs_bytes) = pak.find_file("progs.dat") {
            if let Some(loaded_vm) = ProgsVm::parse(progs_bytes) {
                self.vm = loaded_vm;
            } else {
                self.vm = ProgsVm::empty();
            }
        } else {
            self.vm = ProgsVm::empty();
        }

        self.fx = BuiltinEffects::new();
        self.synced_fx_models = 0;
        self.synced_fx_sounds = 0;
        self.fx.precached_models.push(String::new());
        self.fx.precached_models.push(bsp_path.clone());
        let mut sm_fx: usize = 1;
        while sm_fx < bsp.submodels.len() {
            let mut sname = String::from("*");
            sname.push_str(&format_i32(sm_fx as i32));
            self.fx.precached_models.push(sname);
            sm_fx = sm_fx + 1;
        }
        self.fx.precached_sounds.push(String::new());
        self.synced_cvar_gen = 0;
        self.sync_cvars_into_fx(cvars);
        self.synced_cvar_gen = cvars.generation;

        self.map_name = String::from(map_name);
        self.level_title = String::from(map_name);
        self.sv_time = 1.0;
        self.cl_time = 1.0;
        self.cl_mtime = [1.0, 1.0];

        let map_str_ofs = self.vm.alloc_string(map_name);
        self.vm.set_global_i32(GL_MAPNAME, map_str_ofs);
        self.vm.set_global_f32(GL_TIME, self.sv_time);

        let ent_text = bsp.entities_text.clone();
        self.world_bsp = Some(bsp);

        // Spawn BSP entities via QuakeC classname functions with skill/deathmatch filtering and live BSP.
        let skill = clamp_i32(cvars.get_value("skill") as i32, 0, 3);
        let dm = cvars.get_value("deathmatch") != 0.0;
        let _ = self.vm.spawn_entities_from_bsp_text_with_bsp(
            &ent_text,
            &mut self.fx,
            self.world_bsp.as_ref(),
            skill,
            dm,
        );
        self.drain_fx(pak, con);

        // Initialize player edict (edict #1) at info_player_start if present.
        self.setup_local_player();

        // Populate parm1..parm16 (carried across changelevel or fresh via SetNewParms).
        if self.has_saved_parms {
            let mut pi: usize = 0;
            while pi < 16 {
                self.fx.spawn_parms[pi] = self.saved_parms[pi];
                self.vm.set_global_f32(GL_PARM1 + pi, self.saved_parms[pi]);
                pi = pi + 1;
            }
            self.has_saved_parms = false;
        } else {
            let newp_fn = self.vm.get_global_i32(GL_SETNEWPARMS) as usize;
            if newp_fn > 0 {
                self.vm.set_global_i32(GL_SELF, 1);
                let _ = self
                    .vm
                    .execute_program_with_bsp(newp_fn, &mut self.fx, self.world_bsp.as_ref());
            }
            let mut pi: usize = 0;
            while pi < 16 {
                self.fx.spawn_parms[pi] = self.vm.get_global_f32(GL_PARM1 + pi);
                pi = pi + 1;
            }
        }

        // Run ClientConnect and PutClientInServer if present in progs.dat.
        let cc_fn = self.vm.get_global_i32(GL_CLIENTCONNECT) as usize;
        if cc_fn > 0 {
            self.vm.set_global_i32(GL_SELF, 1);
            let _ = self
                .vm
                .execute_program_with_bsp(cc_fn, &mut self.fx, self.world_bsp.as_ref());
        }
        let put_fn = self.vm.get_global_i32(GL_PUTCLIENTINSERVER) as usize;
        if put_fn > 0 {
            self.vm.set_global_i32(GL_SELF, 1);
            let _ = self
                .vm
                .execute_program_with_bsp(put_fn, &mut self.fx, self.world_bsp.as_ref());
        }
        self.drain_fx(pak, con);

        self.server_active = true;
        self.client_active = true;
        self.signon = 4;
        self.sync_server_to_client();

        let mut ok_msg = String::from("Server spawned: ");
        ok_msg.push_str(map_name);
        con.println(&ok_msg, self.cl_time);
        true
    }

    fn setup_local_player(&mut self) {
        if self.vm.num_edicts < 2 {
            self.vm.num_edicts = 2;
        }
        // Look for info_player_start origin/angle.
        let mut spawn_org = [0.0f32, 0.0, 24.0];
        let mut spawn_ang = [0.0f32, 0.0, 0.0];
        let mut e: usize = 2;
        while e < self.vm.num_edicts {
            if !self.vm.edicts[e].free {
                let cname = self.vm.string_at(self.vm.edicts[e].get_i32(EV_CLASSNAME));
                if cname == "info_player_start" {
                    spawn_org = self.vm.edicts[e].get_vec3(EV_ORIGIN);
                    spawn_ang = self.vm.edicts[e].get_vec3(EV_ANGLES);
                    break;
                }
            }
            e = e + 1;
        }

        let p = &mut self.vm.edicts[1];
        p.free = false;
        p.set_vec3(EV_ORIGIN, spawn_org);
        p.set_vec3(EV_ANGLES, spawn_ang);
        p.set_vec3(EV_V_ANGLE, spawn_ang);
        p.set_vec3(EV_MINS, [-16.0, -16.0, -24.0]);
        p.set_vec3(EV_MAXS, [16.0, 16.0, 32.0]);
        p.set_vec3(EV_VIEW_OFS, [0.0, 0.0, 22.0]);
        p.set_f32(EV_MOVETYPE, MOVETYPE_WALK as f32);
        p.set_f32(EV_SOLID, SOLID_SLIDEBOX as f32);
        p.set_f32(EV_HEALTH, 100.0);
        p.set_f32(EV_MAX_HEALTH, 100.0);
        p.set_f32(EV_TAKEDAMAGE, 2.0);
        p.set_f32(EV_ITEMS, (IT_SHOTGUN | IT_AXE) as f32);
        p.set_f32(EV_WEAPON, IT_SHOTGUN as f32);
        p.set_f32(EV_AMMO_SHELLS, 25.0);
        p.set_f32(EV_CURRENTAMMO, 25.0);
        p.set_f32(EV_FLAGS, (FL_CLIENT | FL_JUMPRELEASED) as f32);
        link_edict_bounds(&mut self.vm, 1);

        self.viewentity = 1;
        self.viewangles = spawn_ang;
    }

    fn sync_cvars_into_fx(&mut self, cvars: &CvarRegistry) {
        let mut i: usize = 0;
        while i < cvars.vars.len() {
            let v = &cvars.vars[i];
            self.fx.register_cvar_snapshot(&v.name, v.value);
            i = i + 1;
        }
    }

    fn drain_fx(&mut self, pak: &PakFilesystem, con: &mut Console) {
        let mut i: usize = 0;
        while i < self.fx.prints.len() {
            con.println(&self.fx.prints[i], self.cl_time);
            i = i + 1;
        }
        self.fx.prints.clear();

        if let Some(cp) = self.fx.centerprint.take() {
            self.centerprint_text = cp;
            self.centerprint_until = self.cl_time + 2.5;
        }

        while self.synced_fx_models < self.fx.precached_models.len() {
            let idx = self.synced_fx_models;
            if !self.fx.precached_models[idx].is_empty() {
                let _ = self.models.precache(&self.fx.precached_models[idx], pak);
            }
            self.synced_fx_models = idx + 1;
        }

        while self.synced_fx_sounds < self.fx.precached_sounds.len() {
            let idx = self.synced_fx_sounds;
            let sname = self.fx.precached_sounds[idx].clone();
            if !sname.is_empty() && !self.has_sound(&sname) && self.sound_precache.len() < MAX_SOUNDS {
                self.sound_precache.push(sname);
            }
            self.synced_fx_sounds = idx + 1;
        }

        i = 0;
        while i < self.fx.lightstyles.len() {
            let ev = &self.fx.lightstyles[i];
            self.lightstyles.set_style(ev.style, &ev.pattern);
            i = i + 1;
        }
        self.fx.lightstyles.clear();

        i = 0;
        while i < self.fx.particles.len() {
            let pev = &self.fx.particles[i];
            self.spawn_particle_burst(pev.origin, pev.dir, pev.color, pev.count);
            i = i + 1;
        }
        self.fx.particles.clear();

        i = 0;
        while i < self.fx.sounds.len() {
            let sev = &self.fx.sounds[i];
            self.pending_sounds.push(PendingSoundTrigger {
                ent_idx: sev.ent_idx,
                channel: sev.channel,
                sample: sev.sample.clone(),
                volume: sev.volume,
                attenuation: sev.attenuation,
                origin: sev.origin,
                is_ambient: sev.is_ambient,
            });
            i = i + 1;
        }
        self.fx.sounds.clear();

        i = 0;
        while i < self.fx.stuffed_cmds.len() {
            self.pending_stuffed_cmds.push(self.fx.stuffed_cmds[i].clone());
            i = i + 1;
        }
        self.fx.stuffed_cmds.clear();

        i = 0;
        while i < self.fx.local_cmds.len() {
            self.pending_stuffed_cmds.push(self.fx.local_cmds[i].clone());
            i = i + 1;
        }
        self.fx.local_cmds.clear();

        i = 0;
        while i < self.fx.static_entities.len() {
            let eidx = self.fx.static_entities[i];
            if eidx < self.vm.edicts.len() {
                let mut b = EntityBaseline::zero();
                b.modelindex = self.vm.edicts[eidx].get_f32(EV_MODELINDEX) as u8;
                b.frame = self.vm.edicts[eidx].get_f32(EV_FRAME) as u8;
                b.skin = self.vm.edicts[eidx].get_f32(EV_SKIN) as u8;
                b.origin = self.vm.edicts[eidx].get_vec3(EV_ORIGIN);
                b.angles = self.vm.edicts[eidx].get_vec3(EV_ANGLES);
                self.static_entities.push(b);
            }
            i = i + 1;
        }
        self.fx.static_entities.clear();

        // Feed QuakeC WriteByte/WriteCoord/WriteShort messages (explosions, beams,
        // gunshots, intermission, secrets, monster kills) directly into the local client parser.
        if !self.fx.msg_buf.is_empty() {
            let msg = self.fx.msg_buf.clone();
            self.fx.msg_buf.clear();
            self.parse_server_message(&msg, pak, con);
        }
    }

    fn has_sound(&self, name: &str) -> bool {
        let mut i: usize = 0;
        while i < self.sound_precache.len() {
            if self.sound_precache[i] == name {
                return true;
            }
            i = i + 1;
        }
        false
    }

    pub fn spawn_particle_burst(&mut self, org: [f32; 3], dir: [f32; 3], color: u8, count: i32) {
        let n = clamp_i32(count, 1, 64);
        let mut k: i32 = 0;
        while k < n && self.particles.len() < 512 {
            let r0 = (self.fx.next_random() - 0.5) * 16.0;
            let r1 = (self.fx.next_random() - 0.5) * 16.0;
            let r2 = (self.fx.next_random() - 0.5) * 16.0;
            self.particles.push(Particle {
                origin: [org[0] + r0, org[1] + r1, org[2] + r2],
                velocity: [dir[0] * 15.0 + r0 * 4.0, dir[1] * 15.0 + r1 * 4.0, dir[2] * 15.0 + r2 * 4.0],
                color: color,
                die: self.cl_time + 0.5 + self.fx.next_random() * 0.6,
                ramp: 0.0,
            });
            k = k + 1;
        }
    }

    pub fn step_server_frame(
        &mut self,
        dt: f32,
        cmd: &UserCmd,
        pak: &PakFilesystem,
        cvars: &CvarRegistry,
        con: &mut Console,
    ) {
        if !self.server_active || self.paused {
            return;
        }
        let step_dt = clamp_f32(dt, 0.001, 0.1);
        self.sv_time = self.sv_time + step_dt;
        self.cl_time = self.sv_time;
        self.vm.set_global_f32(GL_TIME, self.sv_time);
        self.vm.set_global_f32(GL_FRAMETIME, step_dt);
        if self.synced_cvar_gen != cvars.generation {
            self.sync_cvars_into_fx(cvars);
            self.synced_cvar_gen = cvars.generation;
        }

        // Apply player aim, button, and impulse inputs to edict #1 before PlayerPreThink.
        self.vm.edicts[1].set_vec3(EV_V_ANGLE, cmd.viewangles);
        self.vm.edicts[1].set_f32(EV_BUTTON0, if (cmd.buttons & 1) != 0 { 1.0 } else { 0.0 });
        self.vm.edicts[1].set_f32(EV_BUTTON2, if (cmd.buttons & 2) != 0 { 1.0 } else { 0.0 });
        if cmd.impulse != 0 {
            self.vm.edicts[1].set_f32(EV_IMPULSE, cmd.impulse as f32);
        }

        // StartFrame
        let start_fn = self.vm.get_global_i32(GL_STARTFRAME) as usize;
        if start_fn > 0 {
            self.vm.set_global_i32(GL_SELF, 0);
            let _ = self
                .vm
                .execute_program_with_bsp(start_fn, &mut self.fx, self.world_bsp.as_ref());
        }

        // PlayerPreThink
        let pre_fn = self.vm.get_global_i32(GL_PLAYERPRETHINK) as usize;
        if pre_fn > 0 {
            self.vm.set_global_i32(GL_SELF, 1);
            let _ = self
                .vm
                .execute_program_with_bsp(pre_fn, &mut self.fx, self.world_bsp.as_ref());
        }

        // Physics & player movement
        let mut params = PhysParams::standard();
        params.gravity = cvars.get_value("sv_gravity");
        if params.gravity <= 0.0 {
            params.gravity = 800.0;
        }
        let maxspd = cvars.get_value("sv_maxspeed");
        if maxspd > 0.0 {
            params.maxspeed = maxspd;
        }
        let fric = cvars.get_value("sv_friction");
        if fric > 0.0 {
            params.friction = fric;
        }

        if let Some(bsp) = &self.world_bsp {
            sv_client_think(bsp, &mut self.vm, 1, cmd, &params, step_dt);
            sv_physics(bsp, &mut self.vm, &params, step_dt, &mut self.fx);
        }

        // PlayerPostThink
        let post_fn = self.vm.get_global_i32(GL_PLAYERPOSTTHINK) as usize;
        if post_fn > 0 {
            self.vm.set_global_i32(GL_SELF, 1);
            let _ = self
                .vm
                .execute_program_with_bsp(post_fn, &mut self.fx, self.world_bsp.as_ref());
        }

        self.drain_fx(pak, con);
        self.viewangles = cmd.viewangles;
        self.sync_server_to_client();
        self.update_client_effects(step_dt);

        if let Some(next_map) = self.fx.changelevel.take() {
            // Save player carry-over parms (SetChangeParms) across map transition.
            let chg_fn = self.vm.get_global_i32(GL_SETCHANGEPARMS) as usize;
            if chg_fn > 0 {
                self.vm.set_global_i32(GL_SELF, 1);
                let _ = self
                    .vm
                    .execute_program_with_bsp(chg_fn, &mut self.fx, self.world_bsp.as_ref());
            }
            let mut pi: usize = 0;
            while pi < 16 {
                self.saved_parms[pi] = self.vm.get_global_f32(GL_PARM1 + pi);
                pi = pi + 1;
            }
            self.has_saved_parms = true;
            let _ = self.spawn_server(&next_map, pak, cvars, con);
        }
    }

    fn sync_server_to_client(&mut self) {
        let mut e: usize = 1;
        while e < self.vm.num_edicts && e < self.entities.len() {
            if self.vm.edicts[e].free {
                self.entities[e].active = false;
            } else {
                let midx = self.vm.edicts[e].get_f32(EV_MODELINDEX) as u8;
                let ce = &mut self.entities[e];
                ce.active = true;
                ce.modelindex = midx;
                ce.frame = self.vm.edicts[e].get_f32(EV_FRAME) as u8;
                ce.skin = self.vm.edicts[e].get_f32(EV_SKIN) as u8;
                ce.effects = self.vm.edicts[e].get_f32(EV_EFFECTS) as u8;
                ce.origin = self.vm.edicts[e].get_vec3(EV_ORIGIN);
                ce.angles = self.vm.edicts[e].get_vec3(EV_ANGLES);
                ce.msg_origins[0] = ce.origin;
                ce.msg_origins[1] = ce.origin;
                ce.msg_angles[0] = ce.angles;
                ce.msg_angles[1] = ce.angles;
                ce.msgtime = self.cl_time;
            }
            e = e + 1;
        }
        while e < self.entities.len() {
            self.entities[e].active = false;
            e = e + 1;
        }

        // Sync player HUD stats, punchangle, ground state, and teleport fixangle from edict #1.
        let fix_ang = self.vm.edicts[1].get_f32(EV_FIXANGLE) != 0.0;
        let forced_ang = self.vm.edicts[1].get_vec3(EV_ANGLES);
        if fix_ang {
            self.viewangles = forced_ang;
            self.vm.edicts[1].set_f32(EV_FIXANGLE, 0.0);
        }

        let p = &self.vm.edicts[1];
        self.stats[STAT_HEALTH] = p.get_f32(EV_HEALTH) as i32;
        self.stats[STAT_FRAGS] = p.get_f32(EV_FRAGS) as i32;
        self.stats[STAT_ARMOR] = p.get_f32(EV_ARMORVALUE) as i32;
        self.stats[STAT_AMMO] = p.get_f32(EV_CURRENTAMMO) as i32;
        self.stats[STAT_SHELLS] = p.get_f32(EV_AMMO_SHELLS) as i32;
        self.stats[STAT_NAILS] = p.get_f32(EV_AMMO_NAILS) as i32;
        self.stats[STAT_ROCKETS] = p.get_f32(EV_AMMO_ROCKETS) as i32;
        self.stats[STAT_CELLS] = p.get_f32(EV_AMMO_CELLS) as i32;
        self.stats[STAT_ACTIVEWEAPON] = p.get_f32(EV_WEAPON) as i32;
        self.stats[STAT_WEAPONFRAME] = p.get_f32(EV_WEAPONFRAME) as i32;
        self.stats[STAT_TOTALSECRETS] = self.vm.get_global_f32(GL_TOTAL_SECRETS) as i32;
        self.stats[STAT_TOTALMONSTERS] = self.vm.get_global_f32(GL_TOTAL_MONSTERS) as i32;
        self.stats[STAT_SECRETS] = self.vm.get_global_f32(GL_FOUND_SECRETS) as i32;
        self.stats[STAT_MONSTERS] = self.vm.get_global_f32(GL_KILLED_MONSTERS) as i32;
        self.items = p.get_f32(EV_ITEMS) as u32;
        self.onground = ((p.get_f32(EV_FLAGS) as i32) & 512) != 0;
        self.punchangle = p.get_vec3(EV_PUNCHANGLE);
        self.viewheight = p.get_vec3(EV_VIEW_OFS)[2];
        if self.viewheight <= 0.0 {
            self.viewheight = DEFAULT_VIEWHEIGHT as f32;
        }
        let wmodel_str = self.vm.string_at(p.get_i32(EV_WEAPONMODEL));
        if !wmodel_str.is_empty() {
            let mut mi: usize = 1;
            while mi < self.models.names.len() {
                if self.models.names[mi] == wmodel_str {
                    self.stats[STAT_WEAPON] = mi as i32;
                    break;
                }
                mi = mi + 1;
            }
        }
        let _ = EV_MODEL;
        let _ = EV_V_ANGLE;
    }

    pub fn update_client_effects(&mut self, dt: f32) {
        self.lightstyles.animate(self.cl_time);

        // Update particles & expire old ones.
        let mut i: usize = 0;
        while i < self.particles.len() {
            if self.cl_time >= self.particles[i].die {
                let last = self.particles.len() - 1;
                if i < last {
                    self.particles.swap(i, last);
                }
                let _ = self.particles.pop();
            } else {
                self.particles[i].origin =
                    vec3_ma(self.particles[i].origin, dt, self.particles[i].velocity);
                self.particles[i].velocity[2] = self.particles[i].velocity[2] - 40.0 * dt;
                i = i + 1;
            }
        }

        // Expire dynamic lights.
        i = 0;
        while i < self.dlights.len() {
            if self.cl_time >= self.dlights[i].die {
                let last = self.dlights.len() - 1;
                if i < last {
                    self.dlights.swap(i, last);
                }
                let _ = self.dlights.pop();
            } else {
                i = i + 1;
            }
        }

        // Expire lightning beams.
        i = 0;
        while i < self.beams.len() {
            if self.cl_time >= self.beams[i].die {
                let last = self.beams.len() - 1;
                if i < last {
                    self.beams.swap(i, last);
                }
                let _ = self.beams.pop();
            } else {
                i = i + 1;
            }
        }

        self.damage_flash = (self.damage_flash - dt * 2.5).max(0.0);
        self.bonus_flash = (self.bonus_flash - dt * 2.5).max(0.0);
    }

    pub fn start_demo(&mut self, demo_name: &str, pak: &PakFilesystem, con: &mut Console) -> bool {
        let mut path = String::from(demo_name);
        if !ends_with_ascii_ci(demo_name, ".dem") {
            path.push_str(".dem");
        }
        let bytes = match pak.find_file(&path) {
            Some(b) => b.to_vec(),
            None => {
                let mut msg = String::from("Couldn't open demo ");
                msg.push_str(&path);
                con.println(&msg, self.cl_time);
                return false;
            }
        };
        let player = match DemoPlayer::load(bytes) {
            Some(d) => d,
            None => {
                con.println("Invalid .dem demo file", self.cl_time);
                return false;
            }
        };
        self.disconnect();
        self.demo = player;
        self.client_active = true;
        self.cl_time = 0.0;
        self.cl_mtime = [0.0, 0.0];
        let mut msg = String::from("Playing demo ");
        msg.push_str(&path);
        con.println(&msg, self.cl_time);
        true
    }

    pub fn step_demo_frame(&mut self, dt: f32, pak: &PakFilesystem, con: &mut Console) -> bool {
        if !self.demo.active {
            return false;
        }
        self.cl_time = self.cl_time + dt;
        // Pump demo packets until client time catches up to server message time.
        let mut pkt_bytes = match self.demo_pkt_scratch.take() {
            Some(v) => v,
            None => Vec::new(),
        };
        let mut guard: usize = 0;
        while self.demo.active && (self.cl_time >= self.cl_mtime[0] || self.signon < 4) && guard < 16 {
            let mut pkt_ang = [0.0f32; 3];
            pkt_bytes.clear();
            let has_pkt = match self.demo.next_packet() {
                Some((ang, slice)) => {
                    pkt_ang = ang;
                    pkt_bytes.extend_from_slice(slice);
                    true
                }
                None => false,
            };
            if !has_pkt {
                break;
            }
            self.viewangles = pkt_ang;
            self.parse_server_message(&pkt_bytes, pak, con);
            guard = guard + 1;
        }
        self.demo_pkt_scratch = Some(pkt_bytes);
        self.relink_entities();
        self.update_client_effects(dt);
        self.demo.active
    }

    // Authentic WinQuake CL_RelinkEntities: smooth origin & shortest-angle interpolation
    // between server packet timestamps with 100-unit teleport snap and entity EF_* dlights.
    pub fn relink_entities(&mut self) {
        let dt_msg = self.cl_mtime[0] - self.cl_mtime[1];
        let frac = if dt_msg > 0.0001 {
            clamp_f32((self.cl_time - self.cl_mtime[1]) / dt_msg, 0.0, 1.0)
        } else {
            1.0
        };

        let mut ei: usize = 1;
        while ei < self.entities.len() {
            if !self.entities[ei].active {
                ei = ei + 1;
                continue;
            }
            if !self.server_active && self.entities[ei].msgtime != self.cl_mtime[0] {
                self.entities[ei].active = false;
                ei = ei + 1;
                continue;
            }
            let ce = &mut self.entities[ei];
            let dx = ce.msg_origins[0][0] - ce.msg_origins[1][0];
            let dy = ce.msg_origins[0][1] - ce.msg_origins[1][1];
            let dz = ce.msg_origins[0][2] - ce.msg_origins[1][2];
            if dx.abs() > 100.0 || dy.abs() > 100.0 || dz.abs() > 100.0 {
                // Teleport snap (WinQuake cl_main.c: delta > 100 disables interpolation).
                ce.origin = ce.msg_origins[0];
                ce.angles = ce.msg_angles[0];
            } else {
                ce.origin[0] = ce.msg_origins[1][0] + frac * dx;
                ce.origin[1] = ce.msg_origins[1][1] + frac * dy;
                ce.origin[2] = ce.msg_origins[1][2] + frac * dz;
                let mut axis: usize = 0;
                while axis < 3 {
                    let mut da = ce.msg_angles[0][axis] - ce.msg_angles[1][axis];
                    if da > 180.0 {
                        da = da - 360.0;
                    } else if da < -180.0 {
                        da = da + 360.0;
                    }
                    ce.angles[axis] = ce.msg_angles[1][axis] + frac * da;
                    axis = axis + 1;
                }
            }
            ei = ei + 1;
        }
        self.rebuild_frame_dlights();
    }

    pub fn rebuild_frame_dlights(&mut self) {
        self.frame_dlights.clear();
        let mut i: usize = 0;
        while i < self.dlights.len() {
            let dl = &self.dlights[i];
            self.frame_dlights.push(DLight {
                origin: dl.origin,
                radius: dl.radius,
                die: dl.die,
            });
            i = i + 1;
        }
        let mut ei: usize = 1;
        while ei < self.entities.len() {
            let ce = &self.entities[ei];
            if ce.active && ce.effects != 0 {
                if (ce.effects & EF_BRIGHTLIGHT) != 0 {
                    self.frame_dlights.push(DLight {
                        origin: [ce.origin[0], ce.origin[1], ce.origin[2] + 16.0],
                        radius: 400.0,
                        die: self.cl_time + 0.01,
                    });
                }
                if (ce.effects & EF_DIMLIGHT) != 0 {
                    self.frame_dlights.push(DLight {
                        origin: ce.origin,
                        radius: 200.0,
                        die: self.cl_time + 0.01,
                    });
                }
                if (ce.effects & EF_MUZZLEFLASH) != 0 {
                    self.frame_dlights.push(DLight {
                        origin: [ce.origin[0], ce.origin[1], ce.origin[2] + 16.0],
                        radius: 200.0,
                        die: self.cl_time + 0.01,
                    });
                }
            }
            ei = ei + 1;
        }
    }

    // Parse a full Quake Protocol v15 server message payload (network or .dem).
    pub fn parse_server_message(&mut self, payload: &[u8], pak: &PakFilesystem, con: &mut Console) {
        let mut r = MsgReader::new(payload);
        while r.remaining() > 0 && !r.badread {
            let cmd_raw = r.read_byte();
            if cmd_raw < 0 {
                break;
            }
            let cmd = cmd_raw as u8;

            if (cmd & (U_SIGNAL as u8)) != 0 {
                self.parse_entity_update(cmd as u16, &mut r);
                continue;
            }

            if cmd == SVC_NOP {
                continue;
            } else if cmd == SVC_DISCONNECT {
                self.disconnect();
                con.println("Server disconnected", self.cl_time);
                break;
            } else if cmd == SVC_UPDATESTAT {
                let idx = r.read_byte() as usize;
                let val = r.read_long();
                if idx < MAX_CL_STATS {
                    self.stats[idx] = val;
                }
            } else if cmd == SVC_VERSION {
                let ver = r.read_long();
                if ver != PROTOCOL_VERSION {
                    con.println("Incompatible protocol version", self.cl_time);
                }
            } else if cmd == SVC_SETVIEW {
                let ent = r.read_short() as usize;
                if ent < self.entities.len() {
                    self.viewentity = ent;
                }
            } else if cmd == SVC_SOUND {
                let mask = r.read_byte() as u8;
                let vol = if (mask & SND_VOLUME) != 0 {
                    (r.read_byte() as f32) / 255.0
                } else {
                    1.0
                };
                let atten = if (mask & SND_ATTENUATION) != 0 {
                    (r.read_byte() as f32) / 64.0
                } else {
                    1.0
                };
                let chan_ent = r.read_short();
                let sound_num = r.read_byte() as usize;
                let org = [r.read_coord(), r.read_coord(), r.read_coord()];
                let ent = ((chan_ent >> 3) & 0x1fff) as usize;
                let channel = chan_ent & 7;
                if sound_num < self.sound_precache.len() {
                    self.pending_sounds.push(PendingSoundTrigger {
                        ent_idx: ent,
                        channel: channel,
                        sample: self.sound_precache[sound_num].clone(),
                        volume: vol,
                        attenuation: atten,
                        origin: org,
                        is_ambient: false,
                    });
                }
            } else if cmd == SVC_TIME {
                let prev = self.cl_mtime[0];
                self.cl_mtime[1] = prev;
                self.cl_mtime[0] = r.read_float();
                if prev == 0.0 || self.signon < 4 {
                    self.cl_mtime[1] = self.cl_mtime[0];
                    self.cl_time = self.cl_mtime[0];
                }
            } else if cmd == SVC_PRINT {
                let text = r.read_string();
                con.print(&text, self.cl_time);
            } else if cmd == SVC_STUFFTEXT {
                let text = r.read_string();
                self.pending_stuffed_cmds.push(text);
            } else if cmd == SVC_SETANGLE {
                self.viewangles = [r.read_angle(), r.read_angle(), r.read_angle()];
            } else if cmd == SVC_SERVERINFO {
                let _ver = r.read_long();
                let _maxclients = r.read_byte();
                let _gametype = r.read_byte();
                self.level_title = r.read_string();
                self.models.clear();
                self.sound_precache.clear();
                self.sound_precache.push(String::new());
                self.static_entities.clear();

                // Null-terminated model precache list.
                let mut first_bsp = String::new();
                loop {
                    let m = r.read_string();
                    if m.is_empty() {
                        break;
                    }
                    if first_bsp.is_empty() {
                        first_bsp = m.clone();
                    }
                    let _ = self.models.precache(&m, pak);
                }
                // Null-terminated sound precache list.
                loop {
                    let s = r.read_string();
                    if s.is_empty() {
                        break;
                    }
                    if self.sound_precache.len() < MAX_SOUNDS {
                        self.sound_precache.push(s);
                    }
                }
                if !first_bsp.is_empty() {
                    if let Some(bytes) = pak.find_file(&first_bsp) {
                        if let Ok(bsp) = BspModel::parse(&first_bsp, bytes) {
                            self.map_name = first_bsp;
                            self.world_bsp = Some(bsp);
                        }
                    }
                }
            } else if cmd == SVC_LIGHTSTYLE {
                let idx = r.read_byte() as usize;
                let pat = r.read_string();
                if idx < MAX_LIGHTSTYLES {
                    self.lightstyles.set_style(idx, &pat);
                }
            } else if cmd == SVC_UPDATENAME {
                let _slot = r.read_byte();
                let _name = r.read_string();
            } else if cmd == SVC_UPDATEFRAGS {
                let _slot = r.read_byte();
                let _frags = r.read_short();
            } else if cmd == SVC_CLIENTDATA {
                let bits = r.read_short() as u16;
                self.parse_clientdata(bits, &mut r);
            } else if cmd == SVC_STOPSOUND {
                let _chan = r.read_short();
            } else if cmd == SVC_UPDATECOLORS {
                let _slot = r.read_byte();
                let _colors = r.read_byte();
            } else if cmd == SVC_PARTICLE {
                let org = [r.read_coord(), r.read_coord(), r.read_coord()];
                let dir = [
                    (r.read_char() as f32) * 0.0625,
                    (r.read_char() as f32) * 0.0625,
                    (r.read_char() as f32) * 0.0625,
                ];
                let count = r.read_byte();
                let color = r.read_byte() as u8;
                self.spawn_particle_burst(org, dir, color, count);
            } else if cmd == SVC_DAMAGE {
                let armor = r.read_byte();
                let blood = r.read_byte();
                let _from = [r.read_coord(), r.read_coord(), r.read_coord()];
                let amt = ((armor + blood) as f32) * 0.02;
                self.damage_flash = clamp_f32(self.damage_flash + amt, 0.0, 0.75);
            } else if cmd == SVC_SPAWNSTATIC {
                let b = read_baseline(&mut r);
                self.static_entities.push(b);
            } else if cmd == SVC_SPAWNBASELINE {
                let ent_num = r.read_short() as usize;
                let b = read_baseline(&mut r);
                if ent_num < self.entities.len() {
                    self.entities[ent_num].baseline = b.clone_baseline();
                    self.entities[ent_num].modelindex = b.modelindex;
                    self.entities[ent_num].frame = b.frame;
                    self.entities[ent_num].colormap = b.colormap;
                    self.entities[ent_num].skin = b.skin;
                    self.entities[ent_num].origin = b.origin;
                    self.entities[ent_num].angles = b.angles;
                }
            } else if cmd == SVC_TEMP_ENTITY {
                self.parse_temp_entity(&mut r);
            } else if cmd == SVC_SETPAUSE {
                self.paused = r.read_byte() != 0;
            } else if cmd == SVC_SIGNONNUM {
                // Authentic WinQuake CL_SignonReply: receiving signon stage 3 finishes
                // signon and enters SIGNONS (4) so demo/server timing advances at 1.0x.
                let sn = r.read_byte() as u8;
                self.signon = if sn >= 3 { 4 } else { sn };
            } else if cmd == SVC_CENTERPRINT {
                self.centerprint_text = r.read_string();
                self.centerprint_until = self.cl_time + 2.5;
            } else if cmd == SVC_KILLEDMONSTER {
                self.stats[STAT_MONSTERS] = self.stats[STAT_MONSTERS] + 1;
            } else if cmd == SVC_FOUNDSECRET {
                self.stats[STAT_SECRETS] = self.stats[STAT_SECRETS] + 1;
            } else if cmd == SVC_SPAWNSTATICSOUND {
                let org = [r.read_coord(), r.read_coord(), r.read_coord()];
                let sound_num = r.read_byte() as usize;
                let vol = (r.read_byte() as f32) / 255.0;
                let atten = (r.read_byte() as f32) / 64.0;
                if sound_num < self.sound_precache.len() {
                    self.pending_sounds.push(PendingSoundTrigger {
                        ent_idx: 0,
                        channel: 0,
                        sample: self.sound_precache[sound_num].clone(),
                        volume: vol,
                        attenuation: atten,
                        origin: org,
                        is_ambient: true,
                    });
                }
            } else if cmd == SVC_INTERMISSION || cmd == SVC_SELLSCREEN {
                // No payload.
            } else if cmd == SVC_FINALE || cmd == SVC_CUTSCENE {
                let text = r.read_string();
                self.centerprint_text = text;
                self.centerprint_until = self.cl_time + 5.0;
            } else if cmd == SVC_CDTRACK {
                let _track = r.read_byte();
                let _looptrack = r.read_byte();
            } else {
                // Unknown/bad command terminates message parsing cleanly.
                break;
            }
        }
    }

    fn parse_entity_update(&mut self, mut bits: u16, r: &mut MsgReader) {
        if (bits & U_MOREBITS) != 0 {
            let hi = r.read_byte() as u16;
            bits = bits | (hi << 8);
        }
        let ent_num = if (bits & U_LONGENTITY) != 0 {
            r.read_short() as usize
        } else {
            r.read_byte() as usize
        };
        if ent_num >= self.entities.len() {
            return;
        }
        let ce = &mut self.entities[ent_num];
        let forcelink = ce.msgtime != self.cl_mtime[1] || (bits & U_NOLERP) != 0;
        ce.msgtime = self.cl_mtime[0];
        ce.active = true;

        ce.modelindex = if (bits & U_MODEL) != 0 {
            r.read_byte() as u8
        } else {
            ce.baseline.modelindex
        };
        ce.frame = if (bits & U_FRAME) != 0 {
            r.read_byte() as u8
        } else {
            ce.baseline.frame
        };
        ce.colormap = if (bits & U_COLORMAP) != 0 {
            r.read_byte() as u8
        } else {
            ce.baseline.colormap
        };
        ce.skin = if (bits & U_SKIN) != 0 {
            r.read_byte() as u8
        } else {
            ce.baseline.skin
        };
        ce.effects = if (bits & U_EFFECTS) != 0 {
            r.read_byte() as u8
        } else {
            ce.baseline.effects
        };

        ce.msg_origins[1] = ce.msg_origins[0];
        ce.msg_angles[1] = ce.msg_angles[0];

        ce.msg_origins[0][0] = if (bits & U_ORIGIN1) != 0 {
            r.read_coord()
        } else {
            ce.baseline.origin[0]
        };
        ce.msg_angles[0][0] = if (bits & U_ANGLE1) != 0 {
            r.read_angle()
        } else {
            ce.baseline.angles[0]
        };
        ce.msg_origins[0][1] = if (bits & U_ORIGIN2) != 0 {
            r.read_coord()
        } else {
            ce.baseline.origin[1]
        };
        ce.msg_angles[0][1] = if (bits & U_ANGLE2) != 0 {
            r.read_angle()
        } else {
            ce.baseline.angles[1]
        };
        ce.msg_origins[0][2] = if (bits & U_ORIGIN3) != 0 {
            r.read_coord()
        } else {
            ce.baseline.origin[2]
        };
        ce.msg_angles[0][2] = if (bits & U_ANGLE3) != 0 {
            r.read_angle()
        } else {
            ce.baseline.angles[2]
        };

        ce.origin = ce.msg_origins[0];
        ce.angles = ce.msg_angles[0];
        if forcelink {
            ce.msg_origins[1] = ce.msg_origins[0];
            ce.msg_angles[1] = ce.msg_angles[0];
        }
    }

    fn parse_clientdata(&mut self, bits: u16, r: &mut MsgReader) {
        self.viewheight = if (bits & SU_VIEWHEIGHT) != 0 {
            r.read_char() as f32
        } else {
            DEFAULT_VIEWHEIGHT as f32
        };
        if (bits & SU_IDEALPITCH) != 0 {
            let _ = r.read_char();
        }
        let mut i: usize = 0;
        while i < 3 {
            self.punchangle[i] = if (bits & (SU_PUNCH1 << i)) != 0 {
                r.read_char() as f32
            } else {
                0.0
            };
            if (bits & (SU_VELOCITY1 << i)) != 0 {
                let _ = r.read_char();
            }
            i = i + 1;
        }
        // Items are always sent in standard protocol v15.
        self.items = r.read_long() as u32;
        self.onground = (bits & SU_ONGROUND) != 0;
        self.inwater = (bits & SU_INWATER) != 0;

        self.stats[STAT_WEAPONFRAME] = if (bits & SU_WEAPONFRAME) != 0 {
            r.read_byte()
        } else {
            0
        };
        self.stats[STAT_ARMOR] = if (bits & SU_ARMOR) != 0 {
            r.read_byte()
        } else {
            0
        };
        self.stats[STAT_WEAPON] = if (bits & SU_WEAPON) != 0 {
            r.read_byte()
        } else {
            0
        };
        self.stats[STAT_HEALTH] = r.read_short();
        self.stats[STAT_AMMO] = r.read_byte();
        self.stats[STAT_SHELLS] = r.read_byte();
        self.stats[STAT_NAILS] = r.read_byte();
        self.stats[STAT_ROCKETS] = r.read_byte();
        self.stats[STAT_CELLS] = r.read_byte();
        self.stats[STAT_ACTIVEWEAPON] = r.read_byte();
    }

    fn parse_temp_entity(&mut self, r: &mut MsgReader) {
        let te = r.read_byte() as u8;
        if te == TE_LIGHTNING1 || te == TE_LIGHTNING2 || te == TE_LIGHTNING3 || te == TE_BEAM {
            let ent = r.read_short();
            let start = [r.read_coord(), r.read_coord(), r.read_coord()];
            let end = [r.read_coord(), r.read_coord(), r.read_coord()];
            let color = if te == TE_BEAM { 232 } else { 244 };
            let die = self.cl_time + 0.2;
            let mut updated = false;
            let mut i: usize = 0;
            while i < self.beams.len() {
                if self.beams[i].ent_idx == ent {
                    self.beams[i].start = start;
                    self.beams[i].end = end;
                    self.beams[i].die = die;
                    self.beams[i].color = color;
                    updated = true;
                    break;
                }
                i = i + 1;
            }
            if !updated && self.beams.len() < 32 {
                self.beams.push(Beam {
                    ent_idx: ent,
                    start: start,
                    end: end,
                    die: die,
                    color: color,
                });
            }
            return;
        }
        let pos = [r.read_coord(), r.read_coord(), r.read_coord()];
        if te == TE_EXPLOSION2 {
            let color_start = r.read_byte() as u8;
            let _color_len = r.read_byte();
            self.spawn_particle_burst(pos, [0.0, 0.0, 1.0], color_start, 32);
            self.dlights.push(DLight {
                origin: pos,
                radius: 350.0,
                die: self.cl_time + 0.5,
            });
            return;
        }
        if te == TE_EXPLOSION || te == TE_TAREXPLOSION {
            self.spawn_particle_burst(pos, [0.0, 0.0, 1.0], 235, 32);
            self.dlights.push(DLight {
                origin: pos,
                radius: 350.0,
                die: self.cl_time + 0.5,
            });
        } else if te == TE_SPIKE
            || te == TE_SUPERSPIKE
            || te == TE_GUNSHOT
            || te == TE_WIZSPIKE
            || te == TE_KNIGHTSPIKE
        {
            self.spawn_particle_burst(pos, [0.0, 0.0, 0.5], 15, 10);
        } else if te == TE_LAVASPLASH || te == TE_TELEPORT {
            self.spawn_particle_burst(pos, [0.0, 0.0, 1.0], 224, 24);
        }
    }

    pub fn camera_origin(&self) -> [f32; 3] {
        let mut base = if self.viewentity < self.entities.len() {
            let o = self.entities[self.viewentity].origin;
            [o[0], o[1], o[2] + self.viewheight]
        } else {
            [0.0, 0.0, self.viewheight]
        };
        // Authentic subtle vertical view bob while walking on ground (V_CalcBob).
        if self.server_active && self.onground && self.vm.edicts.len() > 1 {
            let vel = self.vm.edicts[1].get_vec3(EV_VELOCITY);
            let hspeed = (vel[0] * vel[0] + vel[1] * vel[1]).sqrt();
            if hspeed > 20.0 {
                let bob = clamp_f32(hspeed / 320.0, 0.0, 1.0) * (self.cl_time * 10.5).sin() * 2.5;
                base[2] = base[2] + bob;
            }
        }
        base
    }

    pub fn render_scene(&mut self, video: &mut Video, gfx: &mut GfxCache, fov: f32, fullbright: bool) {
        let sbar_lines = if video.scale > 0 { 24 * video.scale } else { 24 };
        let view_h = if video.height > sbar_lines {
            video.height - sbar_lines
        } else {
            video.height
        };
        let cam_org = self.camera_origin();
        let cam_ang = vec3_add(self.viewangles, self.punchangle);
        let pixel_aspect = if self.widescreen_aspect {
            10.0 / 9.0
        } else {
            5.0 / 6.0
        };
        let cam = CameraView::build_with_aspect(
            cam_org,
            cam_ang,
            fov,
            video.width,
            view_h,
            pixel_aspect,
            self.cl_time,
            fullbright,
        );

        let mut stats = RenderStats::zero();
        video.clear_zbuf_rows(view_h);
        self.rebuild_frame_dlights();

        if let Some(bsp) = &self.world_bsp {
            // Underwater palette tint.
            let head = if bsp.submodels.is_empty() {
                0
            } else {
                bsp.submodels[0].headnode[0]
            };
            let cont = hull_point_contents(bsp, 0, head, cam_org);
            if cont == CONTENTS_WATER {
                video.shift = PaletteShift {
                    r: 130.0,
                    g: 80.0,
                    b: 50.0,
                    percent: 0.35,
                };
            } else if cont == CONTENTS_SLIME {
                video.shift = PaletteShift {
                    r: 0.0,
                    g: 25.0,
                    b: 5.0,
                    percent: 0.45,
                };
            } else if cont == CONTENTS_LAVA {
                video.shift = PaletteShift {
                    r: 255.0,
                    g: 80.0,
                    b: 0.0,
                    percent: 0.50,
                };
            } else if self.damage_flash > 0.01 {
                video.shift = PaletteShift {
                    r: 240.0,
                    g: 20.0,
                    b: 20.0,
                    percent: self.damage_flash,
                };
            } else if self.bonus_flash > 0.01 {
                video.shift = PaletteShift {
                    r: 215.0,
                    g: 186.0,
                    b: 69.0,
                    percent: self.bonus_flash,
                };
            } else {
                video.shift = PaletteShift::none();
            }

            let view_leaf = bsp.point_in_leaf(cam_org);
            bsp.leaf_pvs_into(view_leaf, &mut self.pvs_scratch);

            render_bsp_world_with_pvs(
                video,
                &cam,
                bsp,
                &self.pvs_scratch,
                &self.lightstyles,
                &self.frame_dlights,
                &mut self.drawn_faces_scratch,
                &mut stats,
            );

            // Render static entities using frustum + PVS culling and live R_LightPoint ambient sampling.
            let mut si: usize = 0;
            while si < self.static_entities.len() {
                let st = &self.static_entities[si];
                let midx = st.modelindex as usize;
                if midx > 0 && midx < self.models.models.len() {
                    match &self.models.models[midx] {
                        CachedModel::MDL(mdl) => {
                            let rad = if mdl.boundingradius > 32.0 {
                                mdl.boundingradius + 16.0
                            } else {
                                48.0
                            };
                            if sphere_in_frustum(&cam, st.origin, rad)
                                && entity_in_pvs(bsp, &self.pvs_scratch, st.origin, 24.0)
                            {
                                let amb = sample_light_point(
                                    bsp,
                                    &self.lightstyles,
                                    &self.frame_dlights,
                                    st.origin,
                                );
                                render_mdl_entity_with_scratch(
                                    video,
                                    &cam,
                                    mdl,
                                    st.origin,
                                    st.angles,
                                    st.frame as usize,
                                    st.skin as usize,
                                    amb,
                                    &mut self.mdl_scratch,
                                    &mut stats,
                                );
                            }
                        }
                        CachedModel::SPR(spr) => {
                            if sphere_in_frustum(&cam, st.origin, 48.0)
                                && entity_in_pvs(bsp, &self.pvs_scratch, st.origin, 16.0)
                            {
                                render_spr_entity(video, &cam, spr, st.origin, st.frame as usize, &mut stats);
                            }
                        }
                        CachedModel::BSP_SUBMODEL(sub) => {
                            render_bsp_submodel(
                                video,
                                &cam,
                                bsp,
                                *sub,
                                st.origin,
                                &self.lightstyles,
                                &self.frame_dlights,
                                &mut stats,
                            );
                        }
                        CachedModel::EMPTY | CachedModel::BSP_WORLD => {}
                    }
                }
                si = si + 1;
            }

            // Render active dynamic entities (skipping viewentity itself) with frustum + PVS culling.
            let mut ei: usize = 1;
            while ei < self.entities.len() {
                let ce = &self.entities[ei];
                if ce.active && ei != self.viewentity {
                    let midx = ce.modelindex as usize;
                    if midx > 0 && midx < self.models.models.len() {
                        match &self.models.models[midx] {
                            CachedModel::MDL(mdl) => {
                                let rad = if mdl.boundingradius > 32.0 {
                                    mdl.boundingradius + 16.0
                                } else {
                                    48.0
                                };
                                if sphere_in_frustum(&cam, ce.origin, rad)
                                    && entity_in_pvs(bsp, &self.pvs_scratch, ce.origin, 24.0)
                                {
                                    let amb = sample_light_point(
                                        bsp,
                                        &self.lightstyles,
                                        &self.frame_dlights,
                                        ce.origin,
                                    );
                                    render_mdl_entity_with_scratch(
                                        video,
                                        &cam,
                                        mdl,
                                        ce.origin,
                                        ce.angles,
                                        ce.frame as usize,
                                        ce.skin as usize,
                                        amb,
                                        &mut self.mdl_scratch,
                                        &mut stats,
                                    );
                                }
                            }
                            CachedModel::SPR(spr) => {
                                if sphere_in_frustum(&cam, ce.origin, 48.0)
                                    && entity_in_pvs(bsp, &self.pvs_scratch, ce.origin, 16.0)
                                {
                                    render_spr_entity(video, &cam, spr, ce.origin, ce.frame as usize, &mut stats);
                                }
                            }
                            CachedModel::BSP_SUBMODEL(sub) => {
                                render_bsp_submodel(
                                    video,
                                    &cam,
                                    bsp,
                                    *sub,
                                    ce.origin,
                                    &self.lightstyles,
                                    &self.frame_dlights,
                                    &mut stats,
                                );
                            }
                            CachedModel::EMPTY | CachedModel::BSP_WORLD => {}
                        }
                    }
                }
                ei = ei + 1;
            }

            // Render viewmodel weapon if enabled and precached.
            if self.draw_viewmodel {
                let widx = self.stats[STAT_WEAPON] as usize;
                if widx > 0 && widx < self.models.models.len() {
                    if let CachedModel::MDL(mdl) = &self.models.models[widx] {
                        let wframe = self.stats[STAT_WEAPONFRAME] as usize;
                        let amb = sample_light_point(
                            bsp,
                            &self.lightstyles,
                            &self.frame_dlights,
                            cam_org,
                        )
                        .max(0.35);
                        let vm_org = [cam_org[0], cam_org[1], cam_org[2] + 2.0];
                        render_mdl_entity_with_depth(
                            video,
                            &cam,
                            mdl,
                            vm_org,
                            cam_ang,
                            wframe,
                            0,
                            amb,
                            1.0,
                            &mut self.mdl_scratch,
                            &mut stats,
                        );
                    }
                }
            }

            render_beams(video, &cam, &self.beams, &mut stats);
            render_particles(video, &cam, &self.particles, &mut stats);
        }

        // Draw Quake status bar (bottom 24 virtual rows).
        self.draw_status_bar(video, gfx);

        // Draw centerprint overlay if active.
        if self.cl_time < self.centerprint_until && !self.centerprint_text.is_empty() {
            let cw = (self.centerprint_text.len() as i32) * 8;
            let cx = ((BASE_W as i32) - cw) / 2;
            video.draw_string(cx.max(8), 64, &self.centerprint_text, true, &gfx.conchars);
        }

        self.last_render_stats = stats;
        let _ = CONTENTS_EMPTY;
    }

    pub fn draw_status_bar(&self, video: &mut Video, gfx: &mut GfxCache) {
        let sbar_y = (BASE_H as i32) - 24;
        if let Some(sbar_pic) = gfx.get_wad_pic("sbar") {
            video.draw_pic(0, sbar_y, sbar_pic, false);
        } else {
            video.draw_fill(0, sbar_y, BASE_W as i32, 24, 18);
            video.draw_fill(0, sbar_y, BASE_W as i32, 1, 110);
        }

        // Armor icon & value.
        let armor_name = if (self.items & IT_ARMOR3) != 0 {
            "sb_armor3"
        } else if (self.items & IT_ARMOR2) != 0 {
            "sb_armor2"
        } else if (self.items & IT_ARMOR1) != 0 {
            "sb_armor1"
        } else {
            ""
        };
        if !armor_name.is_empty() {
            if let Some(apic) = gfx.get_wad_pic(armor_name) {
                video.draw_pic(0, sbar_y, apic, true);
            }
        }
        draw_sbar_num(video, gfx, 24, sbar_y, self.stats[STAT_ARMOR], self.stats[STAT_ARMOR] <= 25);

        // Player face icon.
        let face_name = if self.stats[STAT_HEALTH] >= 80 {
            "face1"
        } else if self.stats[STAT_HEALTH] >= 60 {
            "face2"
        } else if self.stats[STAT_HEALTH] >= 40 {
            "face3"
        } else if self.stats[STAT_HEALTH] >= 20 {
            "face4"
        } else {
            "face5"
        };
        if let Some(fpic) = gfx.get_wad_pic(face_name) {
            video.draw_pic(112, sbar_y, fpic, true);
        }
        draw_sbar_num(
            video,
            gfx,
            136,
            sbar_y,
            self.stats[STAT_HEALTH],
            self.stats[STAT_HEALTH] <= 25,
        );

        // Active ammo icon & count.
        let ammo_icon = if (self.stats[STAT_ACTIVEWEAPON] as u32 & (IT_SHOTGUN | IT_SUPER_SHOTGUN)) != 0 {
            "sb_shells"
        } else if (self.stats[STAT_ACTIVEWEAPON] as u32 & (IT_NAILGUN | IT_SUPER_NAILGUN)) != 0 {
            "sb_nails"
        } else if (self.stats[STAT_ACTIVEWEAPON] as u32
            & (IT_GRENADE_LAUNCHER | IT_ROCKET_LAUNCHER))
            != 0
        {
            "sb_rocket"
        } else if (self.stats[STAT_ACTIVEWEAPON] as u32 & IT_LIGHTNING) != 0 {
            "sb_cells"
        } else {
            ""
        };
        if !ammo_icon.is_empty() {
            if let Some(ic) = gfx.get_wad_pic(ammo_icon) {
                video.draw_pic(224, sbar_y, ic, true);
            }
        }
        draw_sbar_num(
            video,
            gfx,
            248,
            sbar_y,
            self.stats[STAT_AMMO],
            self.stats[STAT_AMMO] <= 10,
        );

        // Keys indicator on far right.
        if (self.items & IT_KEY1) != 0 {
            if let Some(kp) = gfx.get_wad_pic("sb_key1") {
                video.draw_pic(192, sbar_y + 8, kp, true);
            }
        }
        if (self.items & IT_KEY2) != 0 {
            if let Some(kp) = gfx.get_wad_pic("sb_key2") {
                video.draw_pic(208, sbar_y + 8, kp, true);
            }
        }
    }
}

fn draw_sbar_num(video: &mut Video, gfx: &mut GfxCache, x: i32, y: i32, val: i32, alt: bool) {
    let clamped = clamp_i32(val, -99, 999);
    let text = format_i32(clamped);
    let bytes = text.as_bytes();
    let pad = if bytes.len() < 3 { 3 - bytes.len() } else { 0 };
    let mut cx = x + (pad as i32) * 24;
    let mut i: usize = 0;
    while i < bytes.len() {
        let mut pic_name = String::from(if alt { "anum_" } else { "num_" });
        if bytes[i] == b'-' {
            pic_name.push_str("minus");
        } else {
            pic_name.push(bytes[i] as char);
        }
        if let Some(pic) = gfx.get_wad_pic(&pic_name) {
            video.draw_pic(cx, y, pic, true);
        } else {
            video.draw_char(cx + 8, y + 8, bytes[i], &gfx.conchars);
        }
        cx = cx + 24;
        i = i + 1;
    }
}

fn entity_in_pvs(bsp: &BspModel, pvs: &[u8], origin: [f32; 3], z_probe: f32) -> bool {
    if bsp.leafs.is_empty() || pvs.is_empty() {
        return true;
    }
    let l0 = bsp.point_in_leaf(origin);
    if l0 == 0 || BspModel::pvs_leaf_visible(pvs, l0) {
        return true;
    }
    if z_probe > 0.0 {
        let l1 = bsp.point_in_leaf([origin[0], origin[1], origin[2] + z_probe]);
        if l1 == 0 || BspModel::pvs_leaf_visible(pvs, l1) {
            return true;
        }
    }
    false
}

fn ends_with_ascii_ci(s: &str, suffix: &str) -> bool {
    let sb = s.as_bytes();
    let xb = suffix.as_bytes();
    if sb.len() < xb.len() {
        return false;
    }
    let start = sb.len() - xb.len();
    let mut i: usize = 0;
    while i < xb.len() {
        let a = if sb[start + i] >= b'A' && sb[start + i] <= b'Z' {
            sb[start + i] + 32
        } else {
            sb[start + i]
        };
        let b = if xb[i] >= b'A' && xb[i] <= b'Z' {
            xb[i] + 32
        } else {
            xb[i]
        };
        if a != b {
            return false;
        }
        i = i + 1;
    }
    true
}

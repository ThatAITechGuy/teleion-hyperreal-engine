//! Spec-compliant Binary glTF 2.0 (`.glb`) Writer, Skeletal Rigging & Animation Exporter,
//! plus Built-in Binary GLB 2.0 Parser & Strict Validator (`THREE.GLTFLoader` compatible).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use teleion_core::json::{parse_json, JsonValue};
use teleion_core::sha256::sha256_hex;

#[derive(Clone, Debug)]
pub struct PbrMaterialSpec {
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub double_sided: bool,
}

impl Default for PbrMaterialSpec {
    fn default() -> Self {
        Self {
            name: "TeleionPBR".to_string(),
            base_color: [0.82, 0.84, 0.86, 1.0],
            metallic: 0.72,
            roughness: 0.32,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BoneDef {
    pub name: String,
    pub parent: Option<usize>,
    /// World-space bind pose position of this joint.
    pub world_pos: [f32; 3],
}

#[derive(Clone, Debug)]
pub enum AnimOutput {
    Rotation(Vec<[f32; 4]>),    // unit quaternion [qx, qy, qz, qw]
    Translation(Vec<[f32; 3]>), // local translation [tx, ty, tz]
}

#[derive(Clone, Debug)]
pub struct AnimTrack {
    pub bone_index: usize,
    pub output: AnimOutput,
}

#[derive(Clone, Debug)]
pub struct AnimationClip {
    pub name: String,
    pub times: Vec<f32>,
    pub tracks: Vec<AnimTrack>,
}

#[derive(Clone, Debug)]
pub struct SkinRig {
    pub name: String,
    pub bones: Vec<BoneDef>,
    /// Per-vertex 4 bone indices (indices into `bones`).
    pub joints: Vec<[u16; 4]>,
    /// Per-vertex 4 normalized weights summing to 1.0.
    pub weights: Vec<[f32; 4]>,
    pub animations: Vec<AnimationClip>,
}

#[derive(Clone, Debug)]
pub struct MeshData {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Linear/normalized RGBA vertex attributes in [0.0, 1.0] (AO, curvature, patina).
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub material: PbrMaterialSpec,
    pub skin: Option<SkinRig>,
}

#[derive(Clone, Debug)]
pub struct GlbVerifyReport {
    pub valid_magic: bool,
    pub gltf_version: u32,
    pub file_bytes: usize,
    pub sha256: String,
    pub vertices: usize,
    pub triangles: usize,
    pub zero_nans: bool,
    pub degenerate_triangles: usize,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub bbox_matches_accessor: bool,
    pub aligned_buffer_views: bool,
    pub skin_bones: usize,
    pub skin_weights_normalized: bool,
    pub max_weight_sum_err: f32,
    pub animations: usize,
    pub animation_channels: usize,
    pub animation_duration_s: f32,
    pub animation_quats_unit: bool,
    pub passed: bool,
    pub errors: Vec<String>,
}

impl GlbVerifyReport {
    pub fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        m.insert("valid_magic".into(), JsonValue::Bool(self.valid_magic));
        m.insert("gltf_version".into(), JsonValue::Number(self.gltf_version as f64));
        m.insert("file_bytes".into(), JsonValue::Number(self.file_bytes as f64));
        m.insert("sha256".into(), JsonValue::Str(self.sha256.clone()));
        m.insert("vertices".into(), JsonValue::Number(self.vertices as f64));
        m.insert("triangles".into(), JsonValue::Number(self.triangles as f64));
        m.insert("zero_nans".into(), JsonValue::Bool(self.zero_nans));
        m.insert(
            "degenerate_triangles".into(),
            JsonValue::Number(self.degenerate_triangles as f64),
        );
        m.insert(
            "bbox_min".into(),
            JsonValue::Array(self.bbox_min.iter().map(|&v| JsonValue::Number(round4(v))).collect()),
        );
        m.insert(
            "bbox_max".into(),
            JsonValue::Array(self.bbox_max.iter().map(|&v| JsonValue::Number(round4(v))).collect()),
        );
        m.insert(
            "bbox_matches_accessor".into(),
            JsonValue::Bool(self.bbox_matches_accessor),
        );
        m.insert(
            "aligned_buffer_views".into(),
            JsonValue::Bool(self.aligned_buffer_views),
        );
        m.insert("skin_bones".into(), JsonValue::Number(self.skin_bones as f64));
        m.insert(
            "skin_weights_normalized".into(),
            JsonValue::Bool(self.skin_weights_normalized),
        );
        m.insert(
            "max_weight_sum_err".into(),
            JsonValue::Number(self.max_weight_sum_err as f64),
        );
        m.insert("animations".into(), JsonValue::Number(self.animations as f64));
        m.insert(
            "animation_channels".into(),
            JsonValue::Number(self.animation_channels as f64),
        );
        m.insert(
            "animation_duration_s".into(),
            JsonValue::Number(round4(self.animation_duration_s)),
        );
        m.insert(
            "animation_quats_unit".into(),
            JsonValue::Bool(self.animation_quats_unit),
        );
        m.insert("passed".into(), JsonValue::Bool(self.passed));
        m.insert(
            "errors".into(),
            JsonValue::Array(self.errors.iter().map(|e| JsonValue::Str(e.clone())).collect()),
        );
        JsonValue::Object(m)
    }
}

fn round4(v: f32) -> f64 {
    ((v as f64) * 10000.0).round() / 10000.0
}

struct BinBuilder {
    buf: Vec<u8>,
    views: Vec<JsonValue>,
    accessors: Vec<JsonValue>,
}

impl BinBuilder {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(4 * 1024 * 1024),
            views: Vec::new(),
            accessors: Vec::new(),
        }
    }

    fn pad4(&mut self) {
        while self.buf.len() % 4 != 0 {
            self.buf.push(0);
        }
    }

    fn push_view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.pad4();
        let offset = self.buf.len();
        self.buf.extend_from_slice(bytes);
        let len = bytes.len();
        self.pad4();
        let mut bv = BTreeMap::new();
        bv.insert("buffer".into(), JsonValue::Number(0.0));
        bv.insert("byteOffset".into(), JsonValue::Number(offset as f64));
        bv.insert("byteLength".into(), JsonValue::Number(len as f64));
        if let Some(t) = target {
            bv.insert("target".into(), JsonValue::Number(t as f64));
        }
        let idx = self.views.len();
        self.views.push(JsonValue::Object(bv));
        idx
    }

    fn push_accessor(
        &mut self,
        buffer_view: usize,
        component_type: u32,
        count: usize,
        acc_type: &str,
        normalized: bool,
        min_vals: Option<Vec<f64>>,
        max_vals: Option<Vec<f64>>,
    ) -> usize {
        let mut acc = BTreeMap::new();
        acc.insert("bufferView".into(), JsonValue::Number(buffer_view as f64));
        acc.insert("componentType".into(), JsonValue::Number(component_type as f64));
        acc.insert("count".into(), JsonValue::Number(count as f64));
        acc.insert("type".into(), JsonValue::Str(acc_type.into()));
        if normalized {
            acc.insert("normalized".into(), JsonValue::Bool(true));
        }
        if let Some(mn) = min_vals {
            acc.insert(
                "min".into(),
                JsonValue::Array(mn.into_iter().map(JsonValue::Number).collect()),
            );
        }
        if let Some(mx) = max_vals {
            acc.insert(
                "max".into(),
                JsonValue::Array(mx.into_iter().map(JsonValue::Number).collect()),
            );
        }
        let idx = self.accessors.len();
        self.accessors.push(JsonValue::Object(acc));
        idx
    }
}

fn vec3_to_bytes(data: &[[f32; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 12);
    for v in data {
        out.extend_from_slice(&v[0].to_le_bytes());
        out.extend_from_slice(&v[1].to_le_bytes());
        out.extend_from_slice(&v[2].to_le_bytes());
    }
    out
}

fn vec2_to_bytes(data: &[[f32; 2]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 8);
    for v in data {
        out.extend_from_slice(&v[0].to_le_bytes());
        out.extend_from_slice(&v[1].to_le_bytes());
    }
    out
}

fn vec4_to_bytes(data: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 16);
    for v in data {
        out.extend_from_slice(&v[0].to_le_bytes());
        out.extend_from_slice(&v[1].to_le_bytes());
        out.extend_from_slice(&v[2].to_le_bytes());
        out.extend_from_slice(&v[3].to_le_bytes());
    }
    out
}

fn rgba_u8_to_bytes(data: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 4);
    for c in data {
        for &ch in c {
            let b = (ch.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out.push(b);
        }
    }
    out
}

fn u16x4_to_bytes(data: &[[u16; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 8);
    for j in data {
        for &idx in j {
            out.extend_from_slice(&idx.to_le_bytes());
        }
    }
    out
}

fn u32_to_bytes(data: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 4);
    for &i in data {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out
}

fn f32_to_bytes(data: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 4);
    for &v in data {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Encode a `MeshData` (static or skeletally rigged + animated) into a spec-compliant GLB 2.0 byte buffer.
pub fn encode_glb(mesh: &MeshData) -> Result<Vec<u8>, String> {
    let n_verts = mesh.positions.len();
    if n_verts == 0 || mesh.indices.is_empty() || mesh.indices.len() % 3 != 0 {
        return Err("Invalid empty or non-triangle mesh".into());
    }
    if mesh.normals.len() != n_verts || mesh.uvs.len() != n_verts || mesh.colors.len() != n_verts {
        return Err("Attribute length mismatch in MeshData".into());
    }

    let mut pos_min = [f32::INFINITY; 3];
    let mut pos_max = [f32::NEG_INFINITY; 3];
    for p in &mesh.positions {
        for k in 0..3 {
            if !p[k].is_finite() {
                return Err("Non-finite vertex position".into());
            }
            pos_min[k] = pos_min[k].min(p[k]);
            pos_max[k] = pos_max[k].max(p[k]);
        }
    }

    let mut max_idx = 0u32;
    for &idx in &mesh.indices {
        if (idx as usize) >= n_verts {
            return Err(format!("Index {} out of range ({})", idx, n_verts));
        }
        if idx > max_idx {
            max_idx = idx;
        }
    }

    let mut bb = BinBuilder::new();
    const ARRAY_BUFFER: u32 = 34962;
    const ELEMENT_ARRAY_BUFFER: u32 = 34963;

    let pos_bv = bb.push_view(&vec3_to_bytes(&mesh.positions), Some(ARRAY_BUFFER));
    let pos_acc = bb.push_accessor(
        pos_bv,
        5126,
        n_verts,
        "VEC3",
        false,
        Some(pos_min.iter().map(|&v| v as f64).collect()),
        Some(pos_max.iter().map(|&v| v as f64).collect()),
    );

    let nor_bv = bb.push_view(&vec3_to_bytes(&mesh.normals), Some(ARRAY_BUFFER));
    let nor_acc = bb.push_accessor(nor_bv, 5126, n_verts, "VEC3", false, None, None);

    let uv_bv = bb.push_view(&vec2_to_bytes(&mesh.uvs), Some(ARRAY_BUFFER));
    let uv_acc = bb.push_accessor(uv_bv, 5126, n_verts, "VEC2", false, None, None);

    let col_bv = bb.push_view(&rgba_u8_to_bytes(&mesh.colors), Some(ARRAY_BUFFER));
    let col_acc = bb.push_accessor(col_bv, 5121, n_verts, "VEC4", true, None, None);

    let idx_bv = bb.push_view(&u32_to_bytes(&mesh.indices), Some(ELEMENT_ARRAY_BUFFER));
    let idx_acc = bb.push_accessor(
        idx_bv,
        5125,
        mesh.indices.len(),
        "SCALAR",
        false,
        Some(vec![0.0]),
        Some(vec![max_idx as f64]),
    );

    let mut attributes = BTreeMap::new();
    attributes.insert("POSITION".into(), JsonValue::Number(pos_acc as f64));
    attributes.insert("NORMAL".into(), JsonValue::Number(nor_acc as f64));
    attributes.insert("TEXCOORD_0".into(), JsonValue::Number(uv_acc as f64));
    attributes.insert("COLOR_0".into(), JsonValue::Number(col_acc as f64));

    let mut nodes: Vec<JsonValue> = Vec::new();
    let mut skins_arr: Vec<JsonValue> = Vec::new();
    let mut anims_arr: Vec<JsonValue> = Vec::new();
    let scene_root_nodes: Vec<JsonValue>;

    if let Some(ref skin) = mesh.skin {
        if skin.joints.len() != n_verts || skin.weights.len() != n_verts {
            return Err("Skin joints/weights length mismatch".into());
        }
        let n_bones = skin.bones.len();
        if n_bones == 0 {
            return Err("Skin has 0 bones".into());
        }
        let j_bv = bb.push_view(&u16x4_to_bytes(&skin.joints), Some(ARRAY_BUFFER));
        let j_acc = bb.push_accessor(j_bv, 5123, n_verts, "VEC4", false, None, None);

        let w_bv = bb.push_view(&vec4_to_bytes(&skin.weights), Some(ARRAY_BUFFER));
        let w_acc = bb.push_accessor(w_bv, 5126, n_verts, "VEC4", false, None, None);

        attributes.insert("JOINTS_0".into(), JsonValue::Number(j_acc as f64));
        attributes.insert("WEIGHTS_0".into(), JsonValue::Number(w_acc as f64));

        // Inverse bind matrices: column-major 4x4 translation inverses T(-world_pos).
        // BufferView MUST NOT specify target (glTF 2.0 spec 3.6.2.1).
        let mut ibm_floats = Vec::with_capacity(n_bones * 16);
        for b in &skin.bones {
            let [tx, ty, tz] = b.world_pos;
            let mat_col_major: [f32; 16] = [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                -tx, -ty, -tz, 1.0,
            ];
            ibm_floats.extend_from_slice(&mat_col_major);
        }
        let ibm_bv = bb.push_view(&f32_to_bytes(&ibm_floats), None);
        let ibm_acc = bb.push_accessor(ibm_bv, 5126, n_bones, "MAT4", false, None, None);

        // Node 0: Root container holding Mesh (node 1) + Skeleton root bone (node 2)
        // Node 1: Skinned mesh node
        // Nodes 2..(2 + n_bones): Bone nodes in hierarchy
        let joint_node_base = 2usize;

        // Build children lists for each bone
        let mut bone_children: Vec<Vec<usize>> = vec![Vec::new(); n_bones];
        let mut root_bone_indices: Vec<usize> = Vec::new();
        for (bi, b) in skin.bones.iter().enumerate() {
            if let Some(p) = b.parent {
                bone_children[p].push(joint_node_base + bi);
            } else {
                root_bone_indices.push(joint_node_base + bi);
            }
        }

        let mut root_children = vec![JsonValue::Number(1.0)];
        for &rb in &root_bone_indices {
            root_children.push(JsonValue::Number(rb as f64));
        }

        let mut n0 = BTreeMap::new();
        n0.insert("name".into(), JsonValue::Str(format!("{}_Root", mesh.name)));
        n0.insert("children".into(), JsonValue::Array(root_children));
        nodes.push(JsonValue::Object(n0));

        let mut n1 = BTreeMap::new();
        n1.insert("name".into(), JsonValue::Str(mesh.name.clone()));
        n1.insert("mesh".into(), JsonValue::Number(0.0));
        n1.insert("skin".into(), JsonValue::Number(0.0));
        nodes.push(JsonValue::Object(n1));

        let mut joints_json = Vec::with_capacity(n_bones);
        for (bi, b) in skin.bones.iter().enumerate() {
            let local_t = if let Some(p) = b.parent {
                let pp = skin.bones[p].world_pos;
                [b.world_pos[0] - pp[0], b.world_pos[1] - pp[1], b.world_pos[2] - pp[2]]
            } else {
                b.world_pos
            };
            let mut bn = BTreeMap::new();
            bn.insert("name".into(), JsonValue::Str(b.name.clone()));
            bn.insert(
                "translation".into(),
                JsonValue::Array(local_t.iter().map(|&v| JsonValue::Number(v as f64)).collect()),
            );
            bn.insert(
                "rotation".into(),
                JsonValue::Array(vec![
                    JsonValue::Number(0.0),
                    JsonValue::Number(0.0),
                    JsonValue::Number(0.0),
                    JsonValue::Number(1.0),
                ]),
            );
            if !bone_children[bi].is_empty() {
                bn.insert(
                    "children".into(),
                    JsonValue::Array(
                        bone_children[bi]
                            .iter()
                            .map(|&c| JsonValue::Number(c as f64))
                            .collect(),
                    ),
                );
            }
            nodes.push(JsonValue::Object(bn));
            joints_json.push(JsonValue::Number((joint_node_base + bi) as f64));
        }

        let mut skin_obj = BTreeMap::new();
        skin_obj.insert("name".into(), JsonValue::Str(skin.name.clone()));
        skin_obj.insert(
            "inverseBindMatrices".into(),
            JsonValue::Number(ibm_acc as f64),
        );
        skin_obj.insert(
            "skeleton".into(),
            JsonValue::Number(root_bone_indices.first().copied().unwrap_or(joint_node_base) as f64),
        );
        skin_obj.insert("joints".into(), JsonValue::Array(joints_json));
        skins_arr.push(JsonValue::Object(skin_obj));

        // Animations
        for clip in &skin.animations {
            if clip.times.is_empty() {
                continue;
            }
            let t_min = clip.times.iter().copied().fold(f32::INFINITY, f32::min);
            let t_max = clip.times.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let time_bv = bb.push_view(&f32_to_bytes(&clip.times), None);
            let time_acc = bb.push_accessor(
                time_bv,
                5126,
                clip.times.len(),
                "SCALAR",
                false,
                Some(vec![t_min as f64]),
                Some(vec![t_max as f64]),
            );

            let mut samplers = Vec::new();
            let mut channels = Vec::new();

            for track in &clip.tracks {
                let (out_acc, path_str) = match &track.output {
                    AnimOutput::Rotation(quats) => {
                        let bv = bb.push_view(&vec4_to_bytes(quats), None);
                        let acc = bb.push_accessor(bv, 5126, quats.len(), "VEC4", false, None, None);
                        (acc, "rotation")
                    }
                    AnimOutput::Translation(trans) => {
                        let bv = bb.push_view(&vec3_to_bytes(trans), None);
                        let acc = bb.push_accessor(bv, 5126, trans.len(), "VEC3", false, None, None);
                        (acc, "translation")
                    }
                };
                let sampler_idx = samplers.len();
                let mut samp = BTreeMap::new();
                samp.insert("input".into(), JsonValue::Number(time_acc as f64));
                samp.insert("interpolation".into(), JsonValue::Str("LINEAR".into()));
                samp.insert("output".into(), JsonValue::Number(out_acc as f64));
                samplers.push(JsonValue::Object(samp));

                let mut tgt = BTreeMap::new();
                tgt.insert(
                    "node".into(),
                    JsonValue::Number((joint_node_base + track.bone_index) as f64),
                );
                tgt.insert("path".into(), JsonValue::Str(path_str.into()));

                let mut ch = BTreeMap::new();
                ch.insert("sampler".into(), JsonValue::Number(sampler_idx as f64));
                ch.insert("target".into(), JsonValue::Object(tgt));
                channels.push(JsonValue::Object(ch));
            }

            let mut anim = BTreeMap::new();
            anim.insert("name".into(), JsonValue::Str(clip.name.clone()));
            anim.insert("samplers".into(), JsonValue::Array(samplers));
            anim.insert("channels".into(), JsonValue::Array(channels));
            anims_arr.push(JsonValue::Object(anim));
        }

        scene_root_nodes = vec![JsonValue::Number(0.0)];
    } else {
        let mut n0 = BTreeMap::new();
        n0.insert("name".into(), JsonValue::Str(mesh.name.clone()));
        n0.insert("mesh".into(), JsonValue::Number(0.0));
        nodes.push(JsonValue::Object(n0));
        scene_root_nodes = vec![JsonValue::Number(0.0)];
    }

    let mut pbr = BTreeMap::new();
    pbr.insert(
        "baseColorFactor".into(),
        JsonValue::Array(
            mesh.material
                .base_color
                .iter()
                .map(|&v| JsonValue::Number(v as f64))
                .collect(),
        ),
    );
    pbr.insert(
        "metallicFactor".into(),
        JsonValue::Number(mesh.material.metallic as f64),
    );
    pbr.insert(
        "roughnessFactor".into(),
        JsonValue::Number(mesh.material.roughness as f64),
    );

    let mut mat = BTreeMap::new();
    mat.insert("name".into(), JsonValue::Str(mesh.material.name.clone()));
    mat.insert("pbrMetallicRoughness".into(), JsonValue::Object(pbr));
    mat.insert("alphaMode".into(), JsonValue::Str("OPAQUE".into()));
    mat.insert("doubleSided".into(), JsonValue::Bool(mesh.material.double_sided));
    if mesh.material.emissive.iter().any(|&v| v > 0.0) {
        mat.insert(
            "emissiveFactor".into(),
            JsonValue::Array(
                mesh.material
                    .emissive
                    .iter()
                    .map(|&v| JsonValue::Number(v as f64))
                    .collect(),
            ),
        );
    }

    let mut prim = BTreeMap::new();
    prim.insert("attributes".into(), JsonValue::Object(attributes));
    prim.insert("indices".into(), JsonValue::Number(idx_acc as f64));
    prim.insert("material".into(), JsonValue::Number(0.0));
    prim.insert("mode".into(), JsonValue::Number(4.0));

    let mut mesh_obj = BTreeMap::new();
    mesh_obj.insert("name".into(), JsonValue::Str(mesh.name.clone()));
    mesh_obj.insert("primitives".into(), JsonValue::Array(vec![JsonValue::Object(prim)]));

    let mut scene_obj = BTreeMap::new();
    scene_obj.insert("name".into(), JsonValue::Str("TeleionSymMeshScene".into()));
    scene_obj.insert("nodes".into(), JsonValue::Array(scene_root_nodes));

    let mut asset = BTreeMap::new();
    asset.insert("version".into(), JsonValue::Str("2.0".into()));
    asset.insert(
        "generator".into(),
        JsonValue::Str("teleion-symmesh-rs/0.25.0".into()),
    );

    bb.pad4();
    let bin_len = bb.buf.len();
    let mut buffer_obj = BTreeMap::new();
    buffer_obj.insert("byteLength".into(), JsonValue::Number(bin_len as f64));

    let mut root = BTreeMap::new();
    root.insert("asset".into(), JsonValue::Object(asset));
    root.insert("scene".into(), JsonValue::Number(0.0));
    root.insert("scenes".into(), JsonValue::Array(vec![JsonValue::Object(scene_obj)]));
    root.insert("nodes".into(), JsonValue::Array(nodes));
    root.insert("materials".into(), JsonValue::Array(vec![JsonValue::Object(mat)]));
    root.insert("meshes".into(), JsonValue::Array(vec![JsonValue::Object(mesh_obj)]));
    if !skins_arr.is_empty() {
        root.insert("skins".into(), JsonValue::Array(skins_arr));
    }
    if !anims_arr.is_empty() {
        root.insert("animations".into(), JsonValue::Array(anims_arr));
    }
    root.insert("buffers".into(), JsonValue::Array(vec![JsonValue::Object(buffer_obj)]));
    root.insert("bufferViews".into(), JsonValue::Array(bb.views));
    root.insert("accessors".into(), JsonValue::Array(bb.accessors));

    let mut json_bytes = JsonValue::Object(root).to_json_string().into_bytes();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bb.buf.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());

    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&json_bytes);

    out.extend_from_slice(&(bb.buf.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    out.extend_from_slice(&bb.buf);

    Ok(out)
}

pub fn write_glb_file(path: &Path, mesh: &MeshData) -> Result<GlbVerifyReport, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {}", e))?;
    }
    let bytes = encode_glb(mesh)?;
    fs::write(path, &bytes).map_err(|e| format!("write failed: {}", e))?;
    verify_glb_file(path)
}

pub fn verify_glb_file(path: &Path) -> Result<GlbVerifyReport, String> {
    let bytes = fs::read(path).map_err(|e| format!("read failed: {}", e))?;
    Ok(verify_glb_bytes(&bytes))
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_f32_le(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Independent binary GLB 2.0 parser & spec verifier reading back raw chunks, accessors, skin weights, and animations.
pub fn verify_glb_bytes(raw: &[u8]) -> GlbVerifyReport {
    let mut errors = Vec::new();
    let sha = sha256_hex(raw);

    if raw.len() < 28 {
        errors.push("GLB truncated (< 28 bytes)".into());
        return GlbVerifyReport {
            valid_magic: false,
            gltf_version: 0,
            file_bytes: raw.len(),
            sha256: sha,
            vertices: 0,
            triangles: 0,
            zero_nans: false,
            degenerate_triangles: 0,
            bbox_min: [0.0; 3],
            bbox_max: [0.0; 3],
            bbox_matches_accessor: false,
            aligned_buffer_views: false,
            skin_bones: 0,
            skin_weights_normalized: true,
            max_weight_sum_err: 0.0,
            animations: 0,
            animation_channels: 0,
            animation_duration_s: 0.0,
            animation_quats_unit: true,
            passed: false,
            errors,
        };
    }

    let valid_magic = &raw[0..4] == b"glTF";
    let version = read_u32_le(raw, 4);
    let total_len = read_u32_le(raw, 8) as usize;
    if !valid_magic {
        errors.push("Invalid GLB magic header".into());
    }
    if version != 2 {
        errors.push(format!("Expected glTF version 2, got {}", version));
    }
    if total_len != raw.len() {
        errors.push(format!(
            "GLB header length {} != file size {}",
            total_len,
            raw.len()
        ));
    }

    let json_len = read_u32_le(raw, 12) as usize;
    let json_type = read_u32_le(raw, 16);
    if json_type != 0x4E4F_534A || 20 + json_len + 8 > raw.len() {
        errors.push("Invalid or truncated JSON chunk".into());
    }
    let json_str = std::str::from_utf8(&raw[20..20 + json_len.min(raw.len() - 20)]).unwrap_or("");
    let doc = match parse_json(json_str) {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("JSON parse error: {}", e));
            JsonValue::Null
        }
    };

    let bin_hdr_off = 20 + json_len;
    let (bin_slice, bin_ok) = if bin_hdr_off + 8 <= raw.len() {
        let blen = read_u32_le(raw, bin_hdr_off) as usize;
        let btype = read_u32_le(raw, bin_hdr_off + 4);
        if btype != 0x004E_4942 || bin_hdr_off + 8 + blen > raw.len() {
            errors.push("Invalid or truncated BIN chunk".into());
            (&raw[0..0], false)
        } else {
            (&raw[bin_hdr_off + 8..bin_hdr_off + 8 + blen], true)
        }
    } else {
        errors.push("Missing BIN chunk".into());
        (&raw[0..0], false)
    };

    let bvs = doc.get("bufferViews").and_then(|v| v.as_array());
    let accs = doc.get("accessors").and_then(|v| v.as_array());

    let mut aligned_bvs = bin_ok;
    if let Some(bv_arr) = bvs {
        for (i, bv) in bv_arr.iter().enumerate() {
            let off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
            let len = bv.get("byteLength").and_then(|v| v.as_usize()).unwrap_or(0);
            if off % 4 != 0 || off + len > bin_slice.len() {
                aligned_bvs = false;
                errors.push(format!("bufferView[{}] unaligned or OOB", i));
            }
        }
    }

    let get_acc_slice = |acc_idx: usize| -> Option<(&[u8], usize, u32)> {
        let acc = accs?.get(acc_idx)?;
        let bv_i = acc.get("bufferView")?.as_usize()?;
        let bv = bvs?.get(bv_i)?;
        let off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let len = bv.get("byteLength")?.as_usize()?;
        let cnt = acc.get("count")?.as_usize()?;
        let ctype = acc.get("componentType")?.as_usize()? as u32;
        if off + len <= bin_slice.len() {
            Some((&bin_slice[off..off + len], cnt, ctype))
        } else {
            None
        }
    };

    let mut vertices = 0usize;
    let mut triangles = 0usize;
    let mut zero_nans = true;
    let mut degen_tris = 0usize;
    let mut bbox_min = [f32::INFINITY; 3];
    let mut bbox_max = [f32::NEG_INFINITY; 3];
    let mut bbox_matches_acc = false;
    let mut skin_bones = 0usize;
    let mut skin_weights_ok = true;
    let mut max_w_err = 0.0f32;
    let mut anim_count = 0usize;
    let mut anim_channels = 0usize;
    let mut anim_duration = 0.0f32;
    let mut anim_quats_unit = true;

    if let Some(meshes) = doc.get("meshes").and_then(|v| v.as_array()) {
        if let Some(prim) = meshes
            .first()
            .and_then(|m| m.get("primitives"))
            .and_then(|p| p.as_array())
            .and_then(|a| a.first())
        {
            let attrs = prim.get("attributes");
            let pos_acc_i = attrs.and_then(|a| a.get("POSITION")).and_then(|v| v.as_usize());
            let nor_acc_i = attrs.and_then(|a| a.get("NORMAL")).and_then(|v| v.as_usize());
            let idx_acc_i = prim.get("indices").and_then(|v| v.as_usize());
            let jnt_acc_i = attrs.and_then(|a| a.get("JOINTS_0")).and_then(|v| v.as_usize());
            let wgt_acc_i = attrs.and_then(|a| a.get("WEIGHTS_0")).and_then(|v| v.as_usize());

            let mut parsed_pos: Vec<[f32; 3]> = Vec::new();
            if let Some(pi) = pos_acc_i {
                if let Some((slice, cnt, 5126)) = get_acc_slice(pi) {
                    vertices = cnt;
                    parsed_pos.reserve(cnt);
                    for i in 0..cnt {
                        let o = i * 12;
                        let p = [
                            read_f32_le(slice, o),
                            read_f32_le(slice, o + 4),
                            read_f32_le(slice, o + 8),
                        ];
                        for k in 0..3 {
                            if !p[k].is_finite() {
                                zero_nans = false;
                            } else {
                                bbox_min[k] = bbox_min[k].min(p[k]);
                                bbox_max[k] = bbox_max[k].max(p[k]);
                            }
                        }
                        parsed_pos.push(p);
                    }
                    // Compare bbox to accessor min/max
                    if let Some(acc) = accs.and_then(|a| a.get(pi)) {
                        if let (Some(mn), Some(mx)) = (
                            acc.get("min").and_then(|v| v.as_array()),
                            acc.get("max").and_then(|v| v.as_array()),
                        ) {
                            if mn.len() == 3 && mx.len() == 3 {
                                let mut ok = true;
                                for k in 0..3 {
                                    let a_mn = mn[k].as_f64().unwrap_or(999.0) as f32;
                                    let a_mx = mx[k].as_f64().unwrap_or(-999.0) as f32;
                                    if (a_mn - bbox_min[k]).abs() > 1e-4
                                        || (a_mx - bbox_max[k]).abs() > 1e-4
                                    {
                                        ok = false;
                                    }
                                }
                                bbox_matches_acc = ok;
                            }
                        }
                    }
                }
            }

            if let Some(ni) = nor_acc_i {
                if let Some((slice, cnt, 5126)) = get_acc_slice(ni) {
                    for i in 0..cnt {
                        let o = i * 12;
                        let nx = read_f32_le(slice, o);
                        let ny = read_f32_le(slice, o + 4);
                        let nz = read_f32_le(slice, o + 8);
                        if !nx.is_finite() || !ny.is_finite() || !nz.is_finite() {
                            zero_nans = false;
                        }
                    }
                }
            }

            if let Some(ii) = idx_acc_i {
                if let Some((slice, cnt, 5125)) = get_acc_slice(ii) {
                    triangles = cnt / 3;
                    for t in 0..triangles {
                        let i0 = read_u32_le(slice, t * 12) as usize;
                        let i1 = read_u32_le(slice, t * 12 + 4) as usize;
                        let i2 = read_u32_le(slice, t * 12 + 8) as usize;
                        if i0 >= parsed_pos.len() || i1 >= parsed_pos.len() || i2 >= parsed_pos.len()
                        {
                            errors.push("Triangle index out of bounds".into());
                            break;
                        }
                        if i0 == i1 || i1 == i2 || i2 == i0 {
                            degen_tris += 1;
                            continue;
                        }
                        let a = parsed_pos[i0];
                        let b = parsed_pos[i1];
                        let c = parsed_pos[i2];
                        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                        let cx = e1[1] * e2[2] - e1[2] * e2[1];
                        let cy = e1[2] * e2[0] - e1[0] * e2[2];
                        let cz = e1[0] * e2[1] - e1[1] * e2[0];
                        let area2 = (cx * cx + cy * cy + cz * cz).sqrt();
                        if area2 * 0.5 < 1e-11 {
                            degen_tris += 1;
                        }
                    }
                }
            }

            if let Some(skins) = doc.get("skins").and_then(|v| v.as_array()) {
                if let Some(s0) = skins.first() {
                    skin_bones = s0
                        .get("joints")
                        .and_then(|v| v.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    if let Some(ji) = jnt_acc_i {
                        if let Some((slice, cnt, 5123)) = get_acc_slice(ji) {
                            for i in 0..cnt {
                                for k in 0..4 {
                                    let j = read_u16_le(slice, i * 8 + k * 2) as usize;
                                    if j >= skin_bones {
                                        skin_weights_ok = false;
                                    }
                                }
                            }
                        }
                    }
                    if let Some(wi) = wgt_acc_i {
                        if let Some((slice, cnt, 5126)) = get_acc_slice(wi) {
                            for i in 0..cnt {
                                let mut s = 0.0f32;
                                for k in 0..4 {
                                    let w = read_f32_le(slice, i * 16 + k * 4);
                                    if !w.is_finite() || w < -1e-6 {
                                        zero_nans = false;
                                        skin_weights_ok = false;
                                    }
                                    s += w;
                                }
                                let err = (s - 1.0).abs();
                                if err > max_w_err {
                                    max_w_err = err;
                                }
                                if err > 1e-4 {
                                    skin_weights_ok = false;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(anims) = doc.get("animations").and_then(|v| v.as_array()) {
        anim_count = anims.len();
        for anim in anims {
            let samplers = anim.get("samplers").and_then(|v| v.as_array());
            let channels = anim.get("channels").and_then(|v| v.as_array());
            if let Some(ch_arr) = channels {
                anim_channels += ch_arr.len();
                for ch in ch_arr {
                    let s_idx = ch.get("sampler").and_then(|v| v.as_usize()).unwrap_or(0);
                    let path = ch
                        .get("target")
                        .and_then(|t| t.get_str("path"))
                        .unwrap_or("");
                    if let Some(samp) = samplers.and_then(|sa| sa.get(s_idx)) {
                        if let Some(in_acc) = samp.get("input").and_then(|v| v.as_usize()) {
                            if let Some((slice, cnt, 5126)) = get_acc_slice(in_acc) {
                                let mut prev = -1.0f32;
                                for i in 0..cnt {
                                    let t = read_f32_le(slice, i * 4);
                                    if !t.is_finite() || t < prev {
                                        zero_nans = false;
                                    }
                                    if t > anim_duration {
                                        anim_duration = t;
                                    }
                                    prev = t;
                                }
                            }
                        }
                        if path == "rotation" {
                            if let Some(out_acc) = samp.get("output").and_then(|v| v.as_usize()) {
                                if let Some((slice, cnt, 5126)) = get_acc_slice(out_acc) {
                                    for i in 0..cnt {
                                        let qx = read_f32_le(slice, i * 16);
                                        let qy = read_f32_le(slice, i * 16 + 4);
                                        let qz = read_f32_le(slice, i * 16 + 8);
                                        let qw = read_f32_le(slice, i * 16 + 12);
                                        let len = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
                                        if !len.is_finite() || (len - 1.0).abs() > 1e-3 {
                                            anim_quats_unit = false;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !zero_nans {
        errors.push("Detected NaN/Inf in binary buffers".into());
    }
    if degen_tris > 0 {
        errors.push(format!("Detected {} degenerate triangles", degen_tris));
    }
    if !bbox_matches_acc {
        errors.push("Parsed POSITION bbox disagrees with accessor min/max".into());
    }
    if !skin_weights_ok {
        errors.push(format!(
            "Skin joint/weight validation failed (max_err={})",
            max_w_err
        ));
    }
    if !anim_quats_unit {
        errors.push("Non-unit animation quaternion detected".into());
    }

    let passed = valid_magic
        && version == 2
        && zero_nans
        && degen_tris == 0
        && bbox_matches_acc
        && aligned_bvs
        && skin_weights_ok
        && anim_quats_unit
        && errors.is_empty();

    GlbVerifyReport {
        valid_magic,
        gltf_version: version,
        file_bytes: raw.len(),
        sha256: sha,
        vertices,
        triangles,
        zero_nans,
        degenerate_triangles: degen_tris,
        bbox_min: if bbox_min[0].is_finite() { bbox_min } else { [0.0; 3] },
        bbox_max: if bbox_max[0].is_finite() { bbox_max } else { [0.0; 3] },
        bbox_matches_accessor: bbox_matches_acc,
        aligned_buffer_views: aligned_bvs,
        skin_bones,
        skin_weights_normalized: skin_weights_ok,
        max_weight_sum_err: max_w_err,
        animations: anim_count,
        animation_channels: anim_channels,
        animation_duration_s: anim_duration,
        animation_quats_unit: anim_quats_unit,
        passed,
        errors,
    }
}

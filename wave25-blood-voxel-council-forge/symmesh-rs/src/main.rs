//! teleion-symmesh-rs — Zero-Dependency Rust Combinatorial 3D, Multi-Voxel Benchmark,
//! Skeletal GLB 2.0 Exporter & 2.5D-to-3D Reference-Embedding Ratchet.

extern crate teleion_core;

mod combinatorial;
mod embed_ratchet;
mod glb_writer;
mod voxels;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use teleion_core::json::JsonValue;
use teleion_core::png_io::ImageBuf;

use crate::combinatorial::{
    audit_mesh_topology, build_closed_parametric_shell, build_dihedral_svdag_sanctuary,
    build_sentinel_bilateral_rigged, compute_smooth_normals,
};
use crate::embed_ratchet::{
    build_relic_with_embedding_ratchet, cosine_similarity, extract_visual_embedding_32d,
};
use crate::glb_writer::{
    encode_glb, verify_glb_bytes, write_glb_file, AnimOutput, AnimTrack, AnimationClip, BoneDef,
    MeshData, PbrMaterialSpec, SkinRig,
};
use crate::voxels::run_voxel_benchmark;

fn run_self_test() -> Result<(), String> {
    println!("[self-test] 1/4 Verifying watertight closed manifold + GLB 2.0 round-trip with skeletal rig & animation...");
    let part = build_closed_parametric_shell(24, 16, [0.7, 0.72, 0.75], 0, |u, v| {
        let th = u * 2.0 * std::f32::consts::PI;
        let ph = (1.0 - v) * std::f32::consts::PI;
        [ph.sin() * th.cos(), ph.cos() + 1.0, ph.sin() * th.sin()]
    });
    let normals = compute_smooth_normals(&part.positions, &part.indices);
    let n = part.positions.len();
    let colors = vec![[0.72, 0.74, 0.76, 1.0]; n];
    let bones = vec![
        BoneDef { name: "Root".into(), parent: None, world_pos: [0.0, 0.5, 0.0] },
        BoneDef { name: "Tip".into(), parent: Some(0), world_pos: [0.0, 1.5, 0.0] },
    ];
    let mut joints = Vec::with_capacity(n);
    let mut weights = Vec::with_capacity(n);
    for p in &part.positions {
        let w1 = ((p[1] - 0.5) / 1.0).clamp(0.0, 1.0);
        joints.push([0, 1, 0, 0]);
        weights.push([1.0 - w1, w1, 0.0, 0.0]);
    }
    let anim = AnimationClip {
        name: "Test_Pulse".into(),
        times: vec![0.0, 0.5, 1.0],
        tracks: vec![
            AnimTrack {
                bone_index: 1,
                output: AnimOutput::Rotation(vec![
                    [0.0, 0.0, 0.0, 1.0],
                    [0.0, 0.38268343, 0.0, 0.9238795],
                    [0.0, 0.0, 0.0, 1.0],
                ]),
            },
            AnimTrack {
                bone_index: 0,
                output: AnimOutput::Translation(vec![
                    [0.0, 0.5, 0.0],
                    [0.0, 0.55, 0.0],
                    [0.0, 0.5, 0.0],
                ]),
            },
        ],
    };
    let test_mesh = MeshData {
        name: "SelfTest_SphereRig".into(),
        positions: part.positions,
        normals,
        uvs: part.uvs,
        colors,
        indices: part.indices,
        material: PbrMaterialSpec::default(),
        skin: Some(SkinRig {
            name: "TestRig".into(),
            bones,
            joints,
            weights,
            animations: vec![anim],
        }),
    };
    let topo = audit_mesh_topology(&test_mesh);
    if !topo.watertight || topo.degenerate_triangles != 0 || !topo.zero_nans {
        return Err(format!("Self-test topology failed: {:?}", topo));
    }
    let glb_bytes = encode_glb(&test_mesh)?;
    let ver = verify_glb_bytes(&glb_bytes);
    if !ver.passed || ver.skin_bones != 2 || ver.animations != 1 || !ver.skin_weights_normalized {
        return Err(format!("Self-test GLB verify failed: {:?}", ver));
    }
    println!(
        "  OK: watertight=true, verts={}, tris={}, bones={}, max_weight_err={:.2e}",
        ver.vertices, ver.triangles, ver.skin_bones, ver.max_weight_sum_err
    );

    println!("[self-test] 2/4 Verifying 32-dim Visual Embedding self-similarity & contrast sensitivity...");
    let mut img_a = ImageBuf::new(64, 64);
    let mut img_b = ImageBuf::new(64, 64);
    for y in 0..64 {
        for x in 0..64 {
            let fx = x as f32 / 63.0;
            let fy = y as f32 / 63.0;
            img_a.set_rgb(x, y, [fx, fy * 0.8, (1.0 - fx) * 0.7]);
            img_b.set_rgb(x, y, [(1.0 - fy) * 0.6, fx * 0.3, fy]);
        }
    }
    let ea = extract_visual_embedding_32d(&img_a);
    let eb = extract_visual_embedding_32d(&img_b);
    let sim_self = cosine_similarity(&ea, &ea);
    let sim_diff = cosine_similarity(&ea, &eb);
    if (sim_self - 1.0).abs() > 1e-5 || sim_diff >= 0.999 {
        return Err(format!(
            "Embedding sanity failed: self={}, diff={}",
            sim_self, sim_diff
        ));
    }
    println!("  OK: self_cos={:.6}, distinct_cos={:.6}", sim_self, sim_diff);

    println!("[self-test] 3/4 Verifying C_2 mirror winding flip preserves outward signed volume...");
    let m_part = build_closed_parametric_shell(16, 12, [0.5, 0.5, 0.5], 0, |u, v| {
        let th = u * 2.0 * std::f32::consts::PI;
        let ph = (1.0 - v) * std::f32::consts::PI;
        [-1.0 + 0.3 * ph.sin() * th.cos(), 0.5 + 0.4 * ph.cos(), 0.3 * ph.sin() * th.sin()]
    });
    let mirrored = m_part.mirror_x(0);
    let mut check = mirrored.clone();
    check.ensure_outward_winding();
    if check.indices != mirrored.indices {
        return Err("Mirrored part had inverted winding!".into());
    }
    println!("  OK: mirrored winding strictly outward");

    println!("[self-test] 4/4 Running live 128^3 Multi-Voxel parity check (5 representations)...");
    let vbench = run_voxel_benchmark();
    for e in &vbench.entries {
        if e.hit_parity_vs_dense_pct < 99.0 {
            return Err(format!(
                "Voxel parity drop for {}: {:.2}%",
                e.name, e.hit_parity_vs_dense_pct
            ));
        }
    }
    println!(
        "  OK: 128^3 ({} voxels, {} occupied, {} active O-Voxel tokens), all 5 reps >= 99% ray parity",
        vbench.total_voxels, vbench.occupied_voxels, vbench.active_surface_tokens
    );

    println!("[self-test] ALL 4 CHECKS PASSED!");
    Ok(())
}

fn run_build_all(ref_image: &Path, out_dir: &Path) -> Result<(), String> {
    let t_total = Instant::now();
    let exports_dir = out_dir.join("exports");
    let reports_dir = out_dir.join("reports");
    fs::create_dir_all(&exports_dir).map_err(|e| format!("mkdir exports failed: {}", e))?;
    fs::create_dir_all(&reports_dir).map_err(|e| format!("mkdir reports failed: {}", e))?;

    // 1. Multi-Voxel 128^3 Benchmark
    println!("[1/4] Running 128x128x128 (2,097,152 voxels) 5-representation Multi-Voxel Benchmark (10,000 rays)...");
    let voxel_report = run_voxel_benchmark();
    for e in &voxel_report.entries {
        println!(
            "  {:24} | build {:6.2} ms | mem {:9} B ({:6.2}x vs dense, {:6.2}x vs 16B PBR) | 10k rays {:6.2} ms ({:5.2}x speedup) | parity {:6.2}%",
            e.name,
            e.build_ms,
            e.memory_bytes,
            e.compression_vs_dense,
            e.compression_vs_dense_pbr16b,
            e.raytrace_10k_ms,
            e.ray_speedup_vs_dense,
            e.hit_parity_vs_dense_pct
        );
    }

    // 2. Hero 1: Sentinel-Bilateral-Rigged.glb (>= 90,000 tris)
    println!("[2/4] Building Hero 1: Sentinel-Bilateral-Rigged.glb (C_2 + Delta(x) + 11 bones + 4s loop animation)...");
    let t1 = Instant::now();
    let sentinel = build_sentinel_bilateral_rigged();
    let sentinel_path = exports_dir.join("Sentinel-Bilateral-Rigged.glb");
    let sentinel_ver = write_glb_file(&sentinel_path, &sentinel.mesh)?;
    let sentinel_ms = t1.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  Exported Sentinel-Bilateral-Rigged.glb: {} tris, {} verts, {} sub-assemblies, {} bones, {} anim ({:.1}s), {} bytes, watertight={}, passed={} ({:.1} ms)",
        sentinel_ver.triangles,
        sentinel_ver.vertices,
        sentinel.sub_assemblies,
        sentinel_ver.skin_bones,
        sentinel_ver.animations,
        sentinel_ver.animation_duration_s,
        sentinel_ver.file_bytes,
        sentinel.audit.watertight,
        sentinel_ver.passed,
        sentinel_ms
    );
    if sentinel_ver.triangles < 90_000 || !sentinel.audit.watertight || !sentinel_ver.passed {
        return Err("Sentinel failed floor/watertight/GLB gate!".into());
    }

    // 3. Hero 2: Dihedral-SVDAG-Sanctuary.glb (>= 115,000 tris)
    println!("[3/4] Building Hero 2: Dihedral-SVDAG-Sanctuary.glb (D_8 brutalist cathedral sanctuary)...");
    let t2 = Instant::now();
    let sanctuary = build_dihedral_svdag_sanctuary();
    let sanctuary_path = exports_dir.join("Dihedral-SVDAG-Sanctuary.glb");
    let sanctuary_ver = write_glb_file(&sanctuary_path, &sanctuary.mesh)?;
    let sanctuary_ms = t2.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  Exported Dihedral-SVDAG-Sanctuary.glb: {} tris, {} verts, {} sub-assemblies, {} bytes, watertight={}, passed={} ({:.1} ms)",
        sanctuary_ver.triangles,
        sanctuary_ver.vertices,
        sanctuary.sub_assemblies,
        sanctuary_ver.file_bytes,
        sanctuary.audit.watertight,
        sanctuary_ver.passed,
        sanctuary_ms
    );
    if sanctuary_ver.triangles < 115_000 || !sanctuary.audit.watertight || !sanctuary_ver.passed {
        return Err("Sanctuary failed floor/watertight/GLB gate!".into());
    }

    // 4. Hero 3: Relic-25D-To-3D-Lifted.glb (>= 85,000 tris + 4-Pass Embedding Ratchet)
    println!("[4/4] Building Hero 3: Relic-25D-To-3D-Lifted.glb (2.5D->3D lift + 4-pass 32-dim Embedding Ratchet)...");
    let t3 = Instant::now();
    let ledger_path = reports_dir.join("symmesh_ratchet_ledger.jsonl");
    let relic = build_relic_with_embedding_ratchet(ref_image, &ledger_path)?;
    let relic_path = exports_dir.join("Relic-25D-To-3D-Lifted.glb");
    let relic_ver = write_glb_file(&relic_path, &relic.mesh)?;
    let relic_ms = t3.elapsed().as_secs_f64() * 1000.0;
    for r in &relic.ledger {
        println!(
            "  Pass {}: cos={:.5} (d={:+.5}) | geo_entropy={:.4} bits (d={:+.4}) | H_p90={:.2} | score={:.5} | accepted={} rollback={} ({:.1} ms)",
            r.pass,
            r.embedding_cosine_similarity,
            r.delta_cosine,
            r.geometric_detail_entropy_bits,
            r.delta_entropy,
            r.mean_curvature_h_p90,
            r.composite_score,
            r.accepted,
            r.rollback_triggered,
            r.elapsed_ms
        );
    }
    println!(
        "  Exported Relic-25D-To-3D-Lifted.glb: {} tris, {} verts, {} bytes, watertight={}, passed={} ({:.1} ms)",
        relic_ver.triangles,
        relic_ver.vertices,
        relic_ver.file_bytes,
        relic.audit.watertight,
        relic_ver.passed,
        relic_ms
    );
    if relic_ver.triangles < 85_000 || !relic.audit.watertight || !relic_ver.passed {
        return Err("Relic failed floor/watertight/GLB gate!".into());
    }

    // Build clean relative-path JSON audit report (ZERO hardcoded home paths!)
    let mut sentinel_obj = BTreeMap::new();
    sentinel_obj.insert("file".into(), JsonValue::Str("exports/Sentinel-Bilateral-Rigged.glb".into()));
    sentinel_obj.insert("symmetry_group".into(), JsonValue::Str("C_2 + bounded Delta(x)".into()));
    sentinel_obj.insert("sub_assemblies".into(), JsonValue::Number(sentinel.sub_assemblies as f64));
    sentinel_obj.insert("delta_rms_mm".into(), JsonValue::Number((sentinel.delta_rms_mm * 1000.0).round() / 1000.0));
    sentinel_obj.insert("delta_max_mm".into(), JsonValue::Number((sentinel.delta_max_mm * 1000.0).round() / 1000.0));
    sentinel_obj.insert("build_ms".into(), JsonValue::Number((sentinel_ms * 100.0).round() / 100.0));
    sentinel_obj.insert("topology".into(), sentinel.audit.to_json());
    sentinel_obj.insert("glb_verification".into(), sentinel_ver.to_json());

    let mut sanctuary_obj = BTreeMap::new();
    sanctuary_obj.insert("file".into(), JsonValue::Str("exports/Dihedral-SVDAG-Sanctuary.glb".into()));
    sanctuary_obj.insert("symmetry_group".into(), JsonValue::Str("D_8 Dihedral Brutalist Cathedral".into()));
    sanctuary_obj.insert("sub_assemblies".into(), JsonValue::Number(sanctuary.sub_assemblies as f64));
    sanctuary_obj.insert("build_ms".into(), JsonValue::Number((sanctuary_ms * 100.0).round() / 100.0));
    sanctuary_obj.insert("topology".into(), sanctuary.audit.to_json());
    sanctuary_obj.insert("glb_verification".into(), sanctuary_ver.to_json());

    let mut relic_obj = BTreeMap::new();
    relic_obj.insert("file".into(), JsonValue::Str("exports/Relic-25D-To-3D-Lifted.glb".into()));
    relic_obj.insert("symmetry_group".into(), JsonValue::Str("2.5D-to-3D Reference Lift + Bilateral Closure".into()));
    relic_obj.insert("ref_image_basename".into(), JsonValue::Str(relic.ref_image_name.clone()));
    relic_obj.insert(
        "ref_image_dimensions".into(),
        JsonValue::Array(vec![
            JsonValue::Number(relic.ref_dimensions[0] as f64),
            JsonValue::Number(relic.ref_dimensions[1] as f64),
        ]),
    );
    relic_obj.insert("ratchet_ledger_file".into(), JsonValue::Str("reports/symmesh_ratchet_ledger.jsonl".into()));
    relic_obj.insert("embedding_dims".into(), JsonValue::Number(32.0));
    let emb_l2_residual = relic
        .ref_embedding_32d
        .iter()
        .zip(relic.final_embedding_32d.iter())
        .map(|(&a, &b)| ((a - b) as f64).powi(2))
        .sum::<f64>()
        .sqrt();
    relic_obj.insert(
        "final_embedding_l2_residual".into(),
        JsonValue::Number((emb_l2_residual * 100000.0).round() / 100000.0),
    );
    relic_obj.insert(
        "ratchet_passes".into(),
        JsonValue::Array(relic.ledger.iter().map(|r| r.to_json()).collect()),
    );
    relic_obj.insert(
        "pass1_to_pass4_cosine_gain".into(),
        JsonValue::Number(
            ((relic.ledger.last().map(|r| r.embedding_cosine_similarity).unwrap_or(0.0)
                - relic.ledger.first().map(|r| r.embedding_cosine_similarity).unwrap_or(0.0))
                * 100000.0)
                .round()
                / 100000.0,
        ),
    );
    relic_obj.insert(
        "pass1_to_pass4_entropy_gain_bits".into(),
        JsonValue::Number(
            ((relic.ledger.last().map(|r| r.geometric_detail_entropy_bits).unwrap_or(0.0)
                - relic.ledger.first().map(|r| r.geometric_detail_entropy_bits).unwrap_or(0.0))
                * 10000.0)
                .round()
                / 10000.0,
        ),
    );
    relic_obj.insert("build_ms".into(), JsonValue::Number((relic_ms * 100.0).round() / 100.0));
    relic_obj.insert("topology".into(), relic.audit.to_json());
    relic_obj.insert("glb_verification".into(), relic_ver.to_json());

    let mut exports_map = BTreeMap::new();
    exports_map.insert("Sentinel-Bilateral-Rigged.glb".into(), JsonValue::Object(sentinel_obj));
    exports_map.insert("Dihedral-SVDAG-Sanctuary.glb".into(), JsonValue::Object(sanctuary_obj));
    exports_map.insert("Relic-25D-To-3D-Lifted.glb".into(), JsonValue::Object(relic_obj));

    let total_tris = sentinel_ver.triangles + sanctuary_ver.triangles + relic_ver.triangles;
    let total_bytes = sentinel_ver.file_bytes + sanctuary_ver.file_bytes + relic_ver.file_bytes;
    let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;

    let mut root = BTreeMap::new();
    root.insert("generator".into(), JsonValue::Str("teleion-symmesh-rs/0.25.0".into()));
    root.insert("total_triangles".into(), JsonValue::Number(total_tris as f64));
    root.insert("total_glb_bytes".into(), JsonValue::Number(total_bytes as f64));
    root.insert(
        "total_glb_mib".into(),
        JsonValue::Number(((total_bytes as f64 / (1024.0 * 1024.0)) * 1000.0).round() / 1000.0),
    );
    root.insert(
        "all_watertight".into(),
        JsonValue::Bool(sentinel.audit.watertight && sanctuary.audit.watertight && relic.audit.watertight),
    );
    root.insert(
        "all_zero_nans".into(),
        JsonValue::Bool(sentinel_ver.zero_nans && sanctuary_ver.zero_nans && relic_ver.zero_nans),
    );
    root.insert(
        "all_glb_verified".into(),
        JsonValue::Bool(sentinel_ver.passed && sanctuary_ver.passed && relic_ver.passed),
    );
    root.insert(
        "triangle_floors_met".into(),
        JsonValue::Bool(
            sentinel_ver.triangles >= 90_000
                && sanctuary_ver.triangles >= 115_000
                && relic_ver.triangles >= 85_000,
        ),
    );
    root.insert("total_elapsed_ms".into(), JsonValue::Number((total_ms * 100.0).round() / 100.0));
    root.insert("voxel_benchmark".into(), voxel_report.to_json());
    root.insert("glb_exports".into(), JsonValue::Object(exports_map));

    let audit_path = reports_dir.join("symmesh_and_voxel_audit.json");
    fs::write(&audit_path, JsonValue::Object(root).to_json_pretty())
        .map_err(|e| format!("Failed writing audit JSON: {}", e))?;

    println!(
        "[DONE] Total: {} tris ({:.2} MiB across 3 verified GLBs) in {:.1} ms -> reports/symmesh_and_voxel_audit.json",
        total_tris,
        total_bytes as f64 / (1024.0 * 1024.0),
        total_ms
    );
    Ok(())
}

fn print_usage() {
    eprintln!("teleion-symmesh-rs — Combinatorial 3D, Multi-Voxel & Rigged GLB 2.0 Forge");
    eprintln!("Usage:");
    eprintln!("  teleion-symmesh-rs --self-test");
    eprintln!("  teleion-symmesh-rs --build-all --ref-image <png> --out-dir <dir>");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() <= 1 {
        print_usage();
        std::process::exit(1);
    }

    let mut do_self_test = false;
    let mut do_build_all = false;
    let mut ref_image: Option<PathBuf> = None;
    let mut out_dir = PathBuf::from(".");

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => do_self_test = true,
            "--build-all" => do_build_all = true,
            "--ref-image" => {
                i += 1;
                if i < args.len() {
                    ref_image = Some(PathBuf::from(&args[i]));
                }
            }
            "--out-dir" => {
                i += 1;
                if i < args.len() {
                    out_dir = PathBuf::from(&args[i]);
                }
            }
            "-h" | "--help" => {
                print_usage();
                return;
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                print_usage();
                std::process::exit(1);
            }
        }
        i += 1;
    }

    if do_self_test {
        if let Err(e) = run_self_test() {
            eprintln!("SELF-TEST FAILED: {}", e);
            std::process::exit(1);
        }
    }

    if do_build_all {
        let Some(ref_p) = ref_image else {
            eprintln!("ERROR: --build-all requires --ref-image <path>");
            std::process::exit(1);
        };
        if let Err(e) = run_build_all(&ref_p, &out_dir) {
            eprintln!("BUILD-ALL FAILED: {}", e);
            std::process::exit(1);
        }
    }
}

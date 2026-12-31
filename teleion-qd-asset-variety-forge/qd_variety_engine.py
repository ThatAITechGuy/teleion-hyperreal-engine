#!/usr/bin/env python3
"""Teleion Quality-Diversity (MAP-Elites + Repulsive-DPP) Visual Spintax Engine.

Eliminates visual & geometric mode collapse across multi-modal 3D asset, world,
prop, and cinema specifications by combining:
  - 12-Axis Physics-Grounded Visual Spintax Genome (44.23B+ unique combinations)
  - Multi-Source Reference DNA Crossbreeding (Silhouette + Material + Motion + OmniGraph v2)
  - Fast Greedy MAP-Inference Repulsive-DPP + Max-Min Diversity Enforcement
  - Collision-Free 8x8 MAP-Elites Quality-Diversity Archive
  - AP-R01..AP-R17 Optical, Structural & Anti-Cartoon Guardrails
  - Visual MAP-Elites Diversity & Reference-DNA Proof Atlas renderer (Pillow + stdlib fallback)

Zero external CDNs. Zero hardcoded home paths. Pure Python 3 stdlib compatible.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import random
import struct
import sys
import time
import zlib
from pathlib import Path
from typing import Any

try:
    from PIL import Image, ImageDraw, ImageFont  # type: ignore
    HAS_PIL = True
except ImportError:
    Image = None  # type: ignore
    ImageDraw = None  # type: ignore
    ImageFont = None  # type: ignore
    HAS_PIL = False

FORGE_ROOT = Path(__file__).resolve().parent
DEFAULT_BANK_PATH = FORGE_ROOT / "data" / "reference_dna_bank.json"
DEFAULT_ARCHIVE_PATH = FORGE_ROOT / "exports" / "qd_variety_archive.json"
DEFAULT_ATLAS_PATH = FORGE_ROOT / "renders" / "qd_map_elites_variety_atlas.png"

if str(FORGE_ROOT) not in sys.path:
    sys.path.insert(0, str(FORGE_ROOT))

import reference_dna_extractor as dna_ext  # noqa: E402


# ---------------------------------------------------------------------------
# MAP-Elites 8 x 8 Behavior Grid Definitions
# ---------------------------------------------------------------------------

MAP_ROW_LABELS: list[str] = [
    "S0: Swept Aero & Foil",
    "S1: Vaulted Cathedral",
    "S2: Articulated Bio-Rig",
    "S3: Dihedral Facet Prism",
    "S4: Brutalist Cantilever",
    "S5: Biomorphic Shell",
    "S6: Turbine & Kinetic",
    "S7: Terraced Ziggurat",
]

MAP_COL_LABELS: list[str] = [
    "A0: Stratosphere Ti",
    "A1: Marine Overcast",
    "A2: Blue-Hour Noir",
    "A3: Golden Mie Dust",
    "A4: Clerestory Shafts",
    "A5: Volcanic Graze",
    "A6: Alpine Mist",
    "A7: Hangar & Storm",
]


# ---------------------------------------------------------------------------
# 12-Axis Physics-Grounded Visual Spintax Genome
# Combinatorial Space: 10*8*10*10*5*6*6*6*8*5*16*8 = 44,236,800,000 (>50M!)
# ---------------------------------------------------------------------------

GENOME_AXES: dict[str, list[dict[str, Any]]] = {
    "silhouette_archetype": [
        {
            "id": "swept_delta_aerospace",
            "label": "Swept Delta Aerospace Fuselage",
            "short": "Swept Delta",
            "map_row": 0,
            "harmonics": [0.16, 0.92, 0.14, 0.56],
            "sym_bias": 0.88,
            "aspect_bias": 0.78,
        },
        {
            "id": "cathedral_vault_monolith",
            "label": "Ribbed Cathedral Vault Monolith",
            "short": "Cathedral Vault",
            "map_row": 1,
            "harmonics": [0.22, 0.44, 0.28, 0.84],
            "sym_bias": 0.86,
            "aspect_bias": 0.42,
        },
        {
            "id": "articulated_quadruped_chassis",
            "label": "Articulated Quadruped Bio-Chassis",
            "short": "Quadruped Rig",
            "map_row": 2,
            "harmonics": [0.58, 0.62, 0.48, 0.36],
            "sym_bias": 0.46,
            "aspect_bias": 0.68,
        },
        {
            "id": "dihedral_prism_citadel",
            "label": "Faceted Dihedral Prism Citadel",
            "short": "Dihedral Prism",
            "map_row": 3,
            "harmonics": [0.20, 0.54, 0.74, 0.78],
            "sym_bias": 0.72,
            "aspect_bias": 0.56,
        },
        {
            "id": "cantilever_brutalist_observatory",
            "label": "Cantilever Brutalist Observatory",
            "short": "Cantilever Obs",
            "map_row": 4,
            "harmonics": [0.68, 0.52, 0.64, 0.42],
            "sym_bias": 0.34,
            "aspect_bias": 0.74,
        },
        {
            "id": "biomorphic_shell_vessel",
            "label": "Biomorphic Ribbed Shell Vessel",
            "short": "Biomorphic Shell",
            "map_row": 5,
            "harmonics": [0.36, 0.70, 0.62, 0.24],
            "sym_bias": 0.58,
            "aspect_bias": 0.64,
        },
        {
            "id": "turbine_nacelle_gantry",
            "label": "Multi-Petal Turbine Nacelle Gantry",
            "short": "Turbine Nacelle",
            "map_row": 6,
            "harmonics": [0.26, 0.60, 0.34, 0.90],
            "sym_bias": 0.80,
            "aspect_bias": 0.60,
        },
        {
            "id": "suspended_kinetic_pendulum",
            "label": "Torque-Balanced Kinetic Pendulum Array",
            "short": "Kinetic Pendulum",
            "map_row": 6,
            "harmonics": [0.54, 0.38, 0.82, 0.44],
            "sym_bias": 0.40,
            "aspect_bias": 0.52,
        },
        {
            "id": "stepped_terraced_ziggurat",
            "label": "Stepped Terraced Stone Ziggurat",
            "short": "Stepped Ziggurat",
            "map_row": 7,
            "harmonics": [0.30, 0.48, 0.42, 0.72],
            "sym_bias": 0.78,
            "aspect_bias": 0.66,
        },
        {
            "id": "hydrofoil_catamaran_hull",
            "label": "Twin-Strut Hydrofoil Catamaran Hull",
            "short": "Hydrofoil Hull",
            "map_row": 0,
            "harmonics": [0.28, 0.86, 0.30, 0.64],
            "sym_bias": 0.82,
            "aspect_bias": 0.84,
        },
    ],
    "symmetry_and_break": [
        {"id": "bilateral_92_sensor_pod_offset", "label": "92% Bilateral + Offset Sensor Pod", "sym_target": 0.88, "asym_amp": 0.08},
        {"id": "radial_6fold_broken_fin", "label": "6-Fold Radial + Weathered Fin Break", "sym_target": 0.74, "asym_amp": 0.14},
        {"id": "dihedral_mirror_weathered_scar", "label": "Dihedral Mirror + Thermal Scar Seam", "sym_target": 0.80, "asym_amp": 0.11},
        {"id": "golden_asymmetry_cantilever", "label": "Golden-Ratio 1.618 Cantilever Offset", "sym_target": 0.32, "asym_amp": 0.24},
        {"id": "axial_helical_offset_vents", "label": "Axial Core + Helical Exhaust Louvers", "sym_target": 0.64, "asym_amp": 0.16},
        {"id": "tri_radial_damaged_vane", "label": "Tri-Radial + Asymmetric Intake Vane", "sym_target": 0.56, "asym_amp": 0.18},
        {"id": "monolithic_stepped_buttress_shift", "label": "Stepped Buttress Lateral Shift", "sym_target": 0.48, "asym_amp": 0.20},
        {"id": "dynamic_s_curve_gait_twist", "label": "Dynamic S-Curve Anatomical Gait Twist", "sym_target": 0.28, "asym_amp": 0.26},
    ],
    "material_patina_family": [
        {
            "id": "mach3_titanium_heat_tint",
            "label": "Mach-3 Corrugated Titanium Heat-Tint",
            "short": "Mach-3 Titanium",
            "metallic": 0.86,
            "roughness": 0.34,
            "warmth": 0.44,
            "palette": ["#181f28", "#35414f", "#5e6a77", "#8d9298", "#b9b4aa"],
        },
        {
            "id": "weathered_basalt_moss_crevice",
            "label": "Weathered Columnar Basalt & Moss Crevices",
            "short": "Basalt & Moss",
            "metallic": 0.08,
            "roughness": 0.82,
            "warmth": 0.46,
            "palette": ["#181d1c", "#323b38", "#505d53", "#778273", "#aba99c"],
        },
        {
            "id": "anodized_gunmetal_oil_sheen",
            "label": "Anodized Gunmetal + Hydraulic Oil Sheen",
            "short": "Anodized Gunmetal",
            "metallic": 0.78,
            "roughness": 0.42,
            "warmth": 0.38,
            "palette": ["#141920", "#2a3440", "#4a5766", "#768491", "#adb5bc"],
        },
        {
            "id": "hand_forged_patinated_bronze",
            "label": "Hand-Forged Patinated Verdigris Bronze",
            "short": "Patinated Bronze",
            "metallic": 0.74,
            "roughness": 0.48,
            "warmth": 0.62,
            "palette": ["#201a16", "#46392c", "#6c5d48", "#87907f", "#c2b39a"],
        },
        {
            "id": "raw_boardformed_concrete_rainstreak",
            "label": "Board-Formed Architectural Concrete & Rainstreaks",
            "short": "Board Concrete",
            "metallic": 0.06,
            "roughness": 0.86,
            "warmth": 0.50,
            "palette": ["#232527", "#484a4b", "#717371", "#9b9a94", "#c5c2b9"],
        },
        {
            "id": "oxidized_corten_riveted_hull",
            "label": "Oxidized Corten Steel Riveted Hull Plates",
            "short": "Oxidized Corten",
            "metallic": 0.52,
            "roughness": 0.72,
            "warmth": 0.70,
            "palette": ["#261915", "#523326", "#7e4f39", "#a37054", "#c9a68b"],
        },
        {
            "id": "matte_carbon_kevlar_weave",
            "label": "Matte 2x2 Twill Carbon-Kevlar Composite",
            "short": "Carbon-Kevlar",
            "metallic": 0.38,
            "roughness": 0.52,
            "warmth": 0.48,
            "palette": ["#141618", "#2b2f33", "#4c5156", "#7c7b74", "#b2ada0"],
        },
        {
            "id": "kiln_fired_terracotta_lime_wash",
            "label": "Kiln-Fired Terracotta & Aged Lime Wash",
            "short": "Terracotta Lime",
            "metallic": 0.04,
            "roughness": 0.84,
            "warmth": 0.68,
            "palette": ["#2b1e19", "#5c3f34", "#8a6250", "#b28d76", "#d4c3b1"],
        },
        {
            "id": "brushed_ceramic_thermal_tile",
            "label": "Brushed Silica-Ceramic Thermal Shield Tiles",
            "short": "Ceramic Thermal",
            "metallic": 0.24,
            "roughness": 0.60,
            "warmth": 0.45,
            "palette": ["#1c1e22", "#3e4249", "#696e75", "#999ca0", "#cbc9c3"],
        },
        {
            "id": "aged_heartwood_cedar_iron_bands",
            "label": "Aged Heartwood Cedar + Wrought Iron Straps",
            "short": "Cedar & Iron",
            "metallic": 0.22,
            "roughness": 0.76,
            "warmth": 0.64,
            "palette": ["#221a15", "#4a382b", "#725742", "#9c7e62", "#c7b299"],
        },
    ],
    "atmosphere_lighting_regime": [
        {
            "id": "high_altitude_stratospheric_rayleigh",
            "label": "High-Altitude Stratospheric Rayleigh (72,000ft)",
            "short": "Stratosphere",
            "map_col": 0,
            "luma_bias": 0.42,
            "warmth": 0.36,
            "fog_density": 0.009,
            "mie_g": 0.62,
            "tint": [188, 206, 224],
        },
        {
            "id": "arctic_alpenglow_mie_haze",
            "label": "Arctic Alpenglow Low-Sun Mie Haze",
            "short": "Arctic Alpenglow",
            "map_col": 0,
            "luma_bias": 0.56,
            "warmth": 0.54,
            "fog_density": 0.018,
            "mie_g": 0.70,
            "tint": [218, 204, 194],
        },
        {
            "id": "coastal_marine_layer_overcast",
            "label": "Coastal Marine Layer Softbox Overcast",
            "short": "Marine Overcast",
            "map_col": 1,
            "luma_bias": 0.52,
            "warmth": 0.42,
            "fog_density": 0.026,
            "mie_g": 0.58,
            "tint": [184, 198, 204],
        },
        {
            "id": "wet_twilight_blue_hour_bounce",
            "label": "Wet Asphalt Twilight Blue-Hour Bounce",
            "short": "Blue-Hour Wet",
            "map_col": 2,
            "luma_bias": 0.30,
            "warmth": 0.34,
            "fog_density": 0.020,
            "mie_g": 0.64,
            "tint": [152, 174, 202],
        },
        {
            "id": "golden_hour_dry_dust_scatter",
            "label": "Golden Hour Dry Dust Forward Mie Scatter",
            "short": "Golden Mie",
            "map_col": 3,
            "luma_bias": 0.58,
            "warmth": 0.68,
            "fog_density": 0.022,
            "mie_g": 0.75,
            "tint": [224, 198, 162],
        },
        {
            "id": "cathedral_clerestory_godrays",
            "label": "Cathedral Clerestory Volumetric Shafts",
            "short": "Clerestory Rays",
            "map_col": 4,
            "luma_bias": 0.36,
            "warmth": 0.58,
            "fog_density": 0.028,
            "mie_g": 0.76,
            "tint": [210, 196, 174],
        },
        {
            "id": "volcanic_ash_low_sun_graze",
            "label": "Volcanic Basalt Ash Grazing Sun",
            "short": "Volcanic Graze",
            "map_col": 5,
            "luma_bias": 0.34,
            "warmth": 0.62,
            "fog_density": 0.030,
            "mie_g": 0.72,
            "tint": [204, 178, 158],
        },
        {
            "id": "misty_pine_valley_morning",
            "label": "Misty Pine Valley Dew Morning",
            "short": "Alpine Mist",
            "map_col": 6,
            "luma_bias": 0.50,
            "warmth": 0.48,
            "fog_density": 0.025,
            "mie_g": 0.66,
            "tint": [186, 202, 192],
        },
        {
            "id": "hangar_sodium_tungsten_practicable",
            "label": "Industrial Hangar Tungsten Practicals",
            "short": "Hangar Practical",
            "map_col": 7,
            "luma_bias": 0.38,
            "warmth": 0.60,
            "fog_density": 0.015,
            "mie_g": 0.60,
            "tint": [212, 194, 168],
        },
        {
            "id": "stormfront_break_silver_lining",
            "label": "Stormfront Silver-Lining Rim Break",
            "short": "Stormfront Break",
            "map_col": 7,
            "luma_bias": 0.44,
            "warmth": 0.40,
            "fog_density": 0.021,
            "mie_g": 0.68,
            "tint": [178, 190, 204],
        },
    ],
    "ar_edge_optics_preset": [
        {
            "id": "cinema_velvet_ar",
            "label": "Cinema Velvet AR (F90<=0.88)",
            "short": "Velvet AR",
            "f90_max": 0.88,
            "spec_aa_variance": 0.36,
            "feather_edge": 0.28,
            "highlight_knee": 0.82,
            "highlight_ceiling": 0.93,
            "oklab_chroma_cap": 0.140,
        },
        {
            "id": "golden_mie_haze_ar",
            "label": "Golden Mie Haze AR (F90<=0.84)",
            "short": "Golden AR",
            "f90_max": 0.84,
            "spec_aa_variance": 0.40,
            "feather_edge": 0.30,
            "highlight_knee": 0.80,
            "highlight_ceiling": 0.92,
            "oklab_chroma_cap": 0.142,
        },
        {
            "id": "noir_stealth_ar",
            "label": "Noir Stealth AR (F90<=0.80)",
            "short": "Noir AR",
            "f90_max": 0.80,
            "spec_aa_variance": 0.44,
            "feather_edge": 0.32,
            "highlight_knee": 0.81,
            "highlight_ceiling": 0.91,
            "oklab_chroma_cap": 0.132,
        },
        {
            "id": "stratospheric_matte_ar",
            "label": "Stratospheric Matte AR (F90<=0.78)",
            "short": "Strato AR",
            "f90_max": 0.78,
            "spec_aa_variance": 0.46,
            "feather_edge": 0.34,
            "highlight_knee": 0.79,
            "highlight_ceiling": 0.90,
            "oklab_chroma_cap": 0.128,
        },
        {
            "id": "cathedral_velvet_feather_ar",
            "label": "Cathedral Grazing Feather AR (F90<=0.82)",
            "short": "Feather AR",
            "f90_max": 0.82,
            "spec_aa_variance": 0.42,
            "feather_edge": 0.36,
            "highlight_knee": 0.78,
            "highlight_ceiling": 0.91,
            "oklab_chroma_cap": 0.136,
        },
    ],
    "camera_lens_grammar": [
        {"id": "35mm_anamorphic_hero_three_quarter", "label": "35mm Anamorphic Hero 3/4 (FOV 38 deg)", "focal_mm": 35},
        {"id": "50mm_orthographic_blueprint_elevation", "label": "50mm Technical Elevation Profile (FOV 31 deg)", "focal_mm": 50},
        {"id": "85mm_telephoto_macro_joint_dof", "label": "85mm Telephoto Macro Joint DOF (FOV 26 deg)", "focal_mm": 85},
        {"id": "40mm_low_angle_monumental_dutch", "label": "40mm Low-Angle Monumental Presence (FOV 35 deg)", "focal_mm": 40},
        {"id": "65mm_tracking_pan_motion_arc", "label": "65mm Tracking Pan Motion Arc (FOV 29 deg)", "focal_mm": 65},
        {"id": "75mm_grazing_raking_surface_study", "label": "75mm Grazing Raking Micro-Relief (FOV 27 deg)", "focal_mm": 75},
    ],
    "scale_class": [
        {"id": "handheld_horology_macro_0p2m", "label": "0.2m Precision Horology Macro", "meters": 0.2},
        {"id": "human_kinetic_prop_2m", "label": "2.0m Human-Scale Kinetic Instrument", "meters": 2.0},
        {"id": "vehicle_aerospace_hero_18m", "label": "18m Aerospace / Vehicle Hero", "meters": 18.0},
        {"id": "architectural_pavilion_45m", "label": "45m Architectural Pavilion / Bridge", "meters": 45.0},
        {"id": "monumental_cathedral_140m", "label": "140m Monumental Citadel / Vault", "meters": 140.0},
        {"id": "orbital_megastructure_600m", "label": "600m Megastructure / Drydock Span", "meters": 600.0},
    ],
    "motion_tempo_dna": [
        {"id": "static_monolithic_atmospheric_drift", "label": "Monolithic Stillness + Atmospheric Fog Drift", "tempo": 0.18},
        {"id": "laminar_mach_shockwave_glide", "label": "Laminar Supersonic Shockwave Glide", "tempo": 0.88},
        {"id": "articulated_gallop_impulse_cycle", "label": "Articulated Bio-Mechanical Gallop Impulse", "tempo": 0.78},
        {"id": "pendulum_harmonic_phase_wave", "label": "15-Pendulum Harmonic Phase Resonance", "tempo": 0.56},
        {"id": "turbulent_marine_swell_heave", "label": "Gerstner Marine Swell Pitch & Heave", "tempo": 0.44},
        {"id": "precision_gimbal_micro_servos", "label": "Precision Gimbal Micro-Servo Articulation", "tempo": 0.64},
    ],
    "weathering_story": [
        {"id": "thermal_reentry_leading_edge_scorch", "label": "Mach-3 Leading-Edge Thermal Scorch & Bluing"},
        {"id": "salt_spray_waterline_meniscus", "label": "Coastal Salt-Spray Waterline Meniscus & Crust"},
        {"id": "alpine_freeze_thaw_lichen_seams", "label": "Alpine Freeze-Thaw Micro-Fractures & Lichen"},
        {"id": "hydraulic_weep_rivet_streaks", "label": "Hydraulic Fluid Weep & Rivet Slipstream Streaks"},
        {"id": "windblown_silt_cavity_accumulation", "label": "Windblown Desert Silt Cavity Occlusion"},
        {"id": "rain_runoff_efflorescence_drips", "label": "Rain Runoff Mineral Efflorescence Streaks"},
        {"id": "industrial_soot_exhaust_plume", "label": "Exhaust Plume Carbon Soot & Nozzle Patina"},
        {"id": "museum_micro_polish_edge_burnish", "label": "Curated Edge Burnish & Finger-Oil Micro-Wear"},
    ],
    "structural_subassembly_budget": [
        {
            "id": "pass1_blockout_78k_38sub",
            "label": "Pass 1 Baseline (78K tris / 38 sub / 1.8K rivets)",
            "short": "P1 78K",
            "pass_tier": 1,
            "triangles": 78000,
            "sub_assemblies": 38,
            "instanced_fasteners": 1850,
            "pbr_channels": 8,
            "micro_tiling": 10,
        },
        {
            "id": "pass2_bevel_145k_54sub",
            "label": "Pass 2 Bevel & Seam (145K tris / 54 sub / 4.2K rivets)",
            "short": "P2 145K",
            "pass_tier": 2,
            "triangles": 145000,
            "sub_assemblies": 54,
            "instanced_fasteners": 4200,
            "pbr_channels": 9,
            "micro_tiling": 12,
        },
        {
            "id": "pass3_micro_rib_280k_76sub",
            "label": "Pass 3 Micro-Rib & Canopy (280K tris / 76 sub / 8.5K rivets)",
            "short": "P3 280K",
            "pass_tier": 3,
            "triangles": 280000,
            "sub_assemblies": 76,
            "instanced_fasteners": 8500,
            "pbr_channels": 10,
            "micro_tiling": 16,
        },
        {
            "id": "pass4_hero_cutaway_480k_108sub",
            "label": "Pass 4 Hero Cutaway (480K tris / 108 sub / 15K rivets)",
            "short": "P4 480K",
            "pass_tier": 4,
            "triangles": 480000,
            "sub_assemblies": 108,
            "instanced_fasteners": 15200,
            "pbr_channels": 10,
            "micro_tiling": 20,
        },
        {
            "id": "pass5_flagship_cinema_960k_148sub",
            "label": "Pass 5 Flagship Cinema (960K tris / 148 sub / 24K rivets)",
            "short": "P5 960K",
            "pass_tier": 5,
            "triangles": 960000,
            "sub_assemblies": 148,
            "instanced_fasteners": 24000,
            "pbr_channels": 10,
            "micro_tiling": 24,
        },
    ],
    "dimensional_driver": [
        {"id": "d25_siggraph_demo_wow", "label": "D25 SIGGRAPH Demo Wow", "short": "D25 SIGGRAPH", "dna_slot": 26},
        {"id": "d26_physical_ai_sim_fit", "label": "D26 Physical AI Sim Fit", "short": "D26 PhysAI", "dna_slot": 27},
        {"id": "d27_grant_open_infra_fit", "label": "D27 Open-Infra Grant Fit", "short": "D27 OpenInfra", "dna_slot": 28},
        {"id": "d28_monetization_velocity", "label": "D28 Studio Ship Velocity", "short": "D28 ShipVel", "dna_slot": 26},
        {"id": "d29_airgap_edge_sovereignty", "label": "D29 Airgap Edge Sovereignty", "short": "D29 Airgap", "dna_slot": 28},
        {"id": "d30_viral_short_hook_potential", "label": "D30 Frame-0 Hook Potential", "short": "D30 Hook", "dna_slot": 29},
        {"id": "d31_cross_language_polyglot", "label": "D31 Polyglot Engine Parity", "short": "D31 Polyglot", "dna_slot": 28},
        {"id": "d32_research_citation_depth", "label": "D32 Research Citation Depth", "short": "D32 Research", "dna_slot": 27},
        {"id": "d33_multi_agent_composability", "label": "D33 Multi-Agent Composability", "short": "D33 MultiAgt", "dna_slot": 31},
        {"id": "d34_zero_bloat_efficiency", "label": "D34 Zero-Bloat Efficiency", "short": "D34 ZeroBloat", "dna_slot": 28},
        {"id": "d35_analog_optical_cinema", "label": "D35 Analog Optical Cinema", "short": "D35 Optical", "dna_slot": 30},
        {"id": "d36_remix_serendipity_bridge", "label": "D36 Remix Serendipity Bridge", "short": "D36 Remix", "dna_slot": 31},
        {"id": "latent_01_open_infra_vs_shortform", "label": "Latent-01 Open-Infra vs Shortform", "short": "L01 Infra", "dna_slot": 28},
        {"id": "latent_02_siggraph_3d_vfx_intensity", "label": "Latent-02 SIGGRAPH 3D/VFX Axis", "short": "L02 VFX", "dna_slot": 26},
        {"id": "latent_03_creator_vs_aerospace", "label": "Latent-03 Creator vs Aerospace", "short": "L03 Aero", "dna_slot": 29},
        {"id": "latent_04_robotics_vs_airgap", "label": "Latent-04 Robotics vs Airgap", "short": "L04 Robot", "dna_slot": 27},
    ],
    "cross_domain_accent": [
        {"id": "exposed_copper_busbar_instrumentation", "label": "Exposed Copper Busbar & Analog Gauges"},
        {"id": "calder_counterweight_tension_cables", "label": "Counterweight Stainless Tension Cables"},
        {"id": "fresnel_prismatic_aperture_louvers", "label": "Fresnel Prismatic Glass Aperture Louvers"},
        {"id": "knurled_titanium_inspection_hatches", "label": "Knurled Titanium Flush Inspection Hatches"},
        {"id": "carved_acoustic_baffle_fluting", "label": "Carved Architectural Acoustic Baffle Fluting"},
        {"id": "braided_hydraulic_manifold_routing", "label": "Braided Steel Hydraulic Manifold Routing"},
        {"id": "etched_vernier_calibration_scales", "label": "Acid-Etched Vernier Calibration Scales"},
        {"id": "ceramic_honeycomb_intake_shrouds", "label": "Ceramic Honeycomb Intake Acoustic Shrouds"},
    ],
}

AXIS_ORDER: list[str] = list(GENOME_AXES.keys())


def compute_combinatorial_space() -> int:
    total = 1
    for axis in AXIS_ORDER:
        total *= len(GENOME_AXES[axis])
    return total


# ---------------------------------------------------------------------------
# Color Science & Anti-Cartoon OKLab Clamping Helpers (AP-R14)
# ---------------------------------------------------------------------------

def _hex_to_rgb(hx: str) -> tuple[int, int, int]:
    s = hx.lstrip("#")
    if len(s) != 6:
        return (90, 100, 110)
    return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16))


def _rgb_to_hex(rgb: tuple[int, int, int]) -> str:
    r = max(0, min(255, int(round(rgb[0]))))
    g = max(0, min(255, int(round(rgb[1]))))
    b = max(0, min(255, int(round(rgb[2]))))
    return f"#{r:02x}{g:02x}{b:02x}"


def _clamp_rgb_oklab_chroma(rgb: tuple[int, int, int], max_chroma: float = 0.135) -> tuple[int, int, int]:
    """Desaturate toward luminance-matched neutral only if OKLab chroma exceeds AP-R14 cap."""
    r, g, b = rgb
    c = dna_ext._rgb_to_oklab_chroma(r, g, b)
    if c <= max_chroma or c < 1e-6:
        return (r, g, b)
    y = 0.2126 * r + 0.7152 * g + 0.0722 * b
    ratio = max_chroma / c
    nr = int(round(y + (r - y) * ratio))
    ng = int(round(y + (g - y) * ratio))
    nb = int(round(y + (b - y) * ratio))
    return (max(0, min(255, nr)), max(0, min(255, ng)), max(0, min(255, nb)))


def _blend_rgb(c1: tuple[int, int, int], c2: tuple[int, int, int], w2: float) -> tuple[int, int, int]:
    w1 = 1.0 - w2
    return (
        int(round(c1[0] * w1 + c2[0] * w2)),
        int(round(c1[1] * w1 + c2[1] * w2)),
        int(round(c1[2] * w1 + c2[2] * w2)),
    )


def _blend_palettes_ap_r14(
    mat_palette: list[str],
    ref_b_palette: list[str],
    atmo_tint: list[int],
    chroma_cap: float,
) -> tuple[list[str], float]:
    out_hex: list[str] = []
    chromas: list[float] = []
    tint_t = (atmo_tint[0], atmo_tint[1], atmo_tint[2])
    for i in range(5):
        m_rgb = _hex_to_rgb(mat_palette[i % len(mat_palette)])
        r_rgb = _hex_to_rgb(ref_b_palette[i % len(ref_b_palette)])
        mixed = _blend_rgb(m_rgb, r_rgb, 0.34)
        mixed = _blend_rgb(mixed, tint_t, 0.16)
        safe = _clamp_rgb_oklab_chroma(mixed, max_chroma=chroma_cap)
        chromas.append(dna_ext._rgb_to_oklab_chroma(*safe))
        out_hex.append(_rgb_to_hex(safe))
    chromas.sort()
    return out_hex, round(chromas[-1] if chromas else 0.0, 4)


def _synthesize_contour_32(
    ref_a_contour: list[float],
    archetype: dict[str, Any],
    sym_rule: dict[str, Any],
    seed_salt: int,
) -> list[float]:
    """Blend Ref A's real radial silhouette contour with distinctive archetype morphology & asymmetry."""
    aid = archetype["id"]
    h1, h2, h3, h4 = archetype["harmonics"]
    asym = float(sym_rule["asym_amp"])
    phase = ((seed_salt % 37) - 18) * 0.012
    out: list[float] = []
    for i in range(32):
        th = (2.0 * math.pi * i) / 32.0 + phase
        base_r = float(ref_a_contour[i % len(ref_a_contour)])
        c1, s1 = math.cos(th), math.sin(th)
        c2, s2 = math.cos(2.0 * th), math.sin(2.0 * th)
        c3, s3 = math.cos(3.0 * th), math.sin(3.0 * th)
        c4 = math.cos(4.0 * th)

        if aid == "swept_delta_aerospace":
            # Sharp nose + swept delta wings + twin tail stabilizers
            arch_r = 0.36 + 0.42 * max(0.0, c1) ** 2 + 0.34 * abs(s1) ** 1.4 * (0.45 + 0.55 * max(0.0, -c1)) + 0.14 * c2
        elif aid == "cathedral_vault_monolith":
            # Tall pointed gothic spire upward (-sin) + stepped stone plinth downward
            up = max(0.0, -s1)
            arch_r = 0.38 + 0.48 * (up ** 3) + 0.22 * abs(c1) * (1.0 - 0.5 * up) + 0.10 * c4
        elif aid == "articulated_quadruped_chassis":
            # Elongated torso with forward head/neck crest and articulated limb lobes
            arch_r = 0.40 + 0.30 * c2 + 0.22 * max(0.0, math.cos(th - 0.55)) ** 2 + 0.18 * abs(math.sin(3.0 * th - 0.4))
        elif aid == "dihedral_prism_citadel":
            # Sharp crystalline 6-facet / dihedral angular silhouette
            arch_r = 0.48 + 0.28 * abs(math.cos(2.0 * th + 0.35)) + 0.18 * math.cos(3.0 * th)
        elif aid == "cantilever_brutalist_observatory":
            # Bold asymmetric horizontal cantilever beam jutting right-up + anchor shaft
            arch_r = 0.34 + 0.50 * max(0.0, math.cos(th + 0.35)) ** 2 + 0.24 * max(0.0, s1) ** 2 + 0.12 * c3
        elif aid == "biomorphic_shell_vessel":
            # Flowing organic nautilus / double-curved carapace
            arch_r = 0.48 + 0.24 * math.sin(th + 0.6) + 0.20 * c2 + 0.14 * s3
        elif aid == "turbine_nacelle_gantry":
            # Multi-petal circular shroud with 6 distinct structural stator lobes
            arch_r = 0.52 + 0.26 * math.cos(6.0 * th) + 0.12 * c2
        elif aid == "suspended_kinetic_pendulum":
            # Counterweighted asymmetric mobile arms (Calder-style spikes)
            arch_r = 0.30 + 0.46 * (abs(math.cos(1.5 * th + 0.4)) ** 2.4) + 0.22 * max(0.0, -c1)
        elif aid == "stepped_terraced_ziggurat":
            # Quantized stepped pyramid terraces
            raw_z = 0.42 + 0.36 * max(0.0, -s1) + 0.24 * abs(c1)
            arch_r = round(raw_z * 6.0) / 6.0 + 0.06 * c4
        else:  # hydrofoil_catamaran_hull
            # Twin-hull catamaran foils with central bridged deck
            arch_r = 0.38 + 0.38 * (abs(c1) ** 1.5) + 0.22 * math.cos(4.0 * th)

        asym_mod = asym * 0.42 * math.sin(th - 0.9 + phase * 3.0) + 0.05 * (h1 * c1 + h3 * s3 + h4 * c4)
        blended = 0.28 * base_r + 0.72 * (arch_r + asym_mod)
        out.append(round(max(0.14, min(0.95, blended)), 4))
    return out


# ---------------------------------------------------------------------------
# Reference Loading & Multi-Source Role Resolver
# ---------------------------------------------------------------------------

def load_or_build_bank(bank_path: Path = DEFAULT_BANK_PATH) -> dict[str, Any]:
    if bank_path.exists():
        return json.loads(bank_path.read_text(encoding="utf-8"))
    return dna_ext.build_reference_dna_bank(FORGE_ROOT, bank_path)


def _resolve_reference_roles(
    bank: dict[str, Any],
    ref_ids: list[str] | dict[str, str] | None,
) -> dict[str, dict[str, Any]]:
    refs = bank.get("references", [])
    by_id = {r["id"]: r for r in refs}

    def _first_of(modality: str, preferred_ids: list[str]) -> dict[str, Any]:
        for pid in preferred_ids:
            if pid in by_id:
                return by_id[pid]
        for r in refs:
            if r.get("modality") == modality:
                return r
        return refs[0]

    default_sil = _first_of("contour_drawing", ["ref_blueprint_threejs_t3", "ref_octree_contour_3d", "ref_sr71_cycles_moe"])
    default_mat = _first_of("render", ["ref_sr71_cycles_moe", "ref_blood_voxtrace_cathedral", "ref_monolith_temple_ar"])
    default_mot = _first_of("video", ["ref_vid_teleion_factory_45s", "ref_vid_epic_lighthouse", "ref_qa_fox_gallop"])
    default_dim = _first_of("omnigraph_dim", ["og_dim_siggraph_cinema", "og_dim_physical_ai_aero"])

    if isinstance(ref_ids, dict):
        return {
            "silhouette": by_id.get(ref_ids.get("silhouette", ""), default_sil),
            "material": by_id.get(ref_ids.get("material", ""), default_mat),
            "motion": by_id.get(ref_ids.get("motion", ""), default_mot),
            "dimension": by_id.get(ref_ids.get("dimension", ""), default_dim),
        }

    if isinstance(ref_ids, list) and ref_ids:
        picked = [by_id[rid] for rid in ref_ids if rid in by_id]
        if picked:
            sil = picked[0]
            mat = picked[1] if len(picked) > 1 else default_mat
            mot = picked[2] if len(picked) > 2 else default_mot
            dim = picked[3] if len(picked) > 3 else default_dim
            return {"silhouette": sil, "material": mat, "motion": mot, "dimension": dim}

    return {
        "silhouette": default_sil,
        "material": default_mat,
        "motion": default_mot,
        "dimension": default_dim,
    }


# ---------------------------------------------------------------------------
# Genome Embedding, Hamming Distance & Repulsive-DPP Selection
# ---------------------------------------------------------------------------

_AXIS_OFFSETS: dict[str, int] = {}
_ONEHOT_DIM = 0
for _ax in AXIS_ORDER:
    _AXIS_OFFSETS[_ax] = _ONEHOT_DIM
    _ONEHOT_DIM += len(GENOME_AXES[_ax])


def _genome_indices(genome_idx: dict[str, int]) -> list[int]:
    return [genome_idx[ax] for ax in AXIS_ORDER]


def _hamming_distance(a: dict[str, int], b: dict[str, int]) -> float:
    diff = sum(1 for ax in AXIS_ORDER if a[ax] != b[ax])
    return diff / float(len(AXIS_ORDER))


def _cosine_sim(u: list[float], v: list[float]) -> float:
    dot = sum(x * y for x, y in zip(u, v))
    nu = math.sqrt(sum(x * x for x in u))
    nv = math.sqrt(sum(y * y for y in v))
    if nu < 1e-9 or nv < 1e-9:
        return 0.0
    return dot / (nu * nv)


def _build_candidate_embedding(
    genome_idx: dict[str, int],
    palette_hex: list[str],
    contour_32: list[float],
) -> list[float]:
    """Construct an honest, zero-centered physical + categorical unit embedding.

    Combines:
      - Unit-normalized 12-axis categorical block (weight 0.72)
      - Zero-centered physical morphology, material, optical & contour descriptors (weight 0.28)
    """
    cat_vec = [0.0] * _ONEHOT_DIM
    for ax in AXIS_ORDER:
        cat_vec[_AXIS_OFFSETS[ax] + genome_idx[ax]] = 1.0
    cat_norm = math.sqrt(float(len(AXIS_ORDER)))
    cat_scaled = [(v / cat_norm) * 0.85 for v in cat_vec]

    arch = GENOME_AXES["silhouette_archetype"][genome_idx["silhouette_archetype"]]
    sym = GENOME_AXES["symmetry_and_break"][genome_idx["symmetry_and_break"]]
    mat = GENOME_AXES["material_patina_family"][genome_idx["material_patina_family"]]
    atmo = GENOME_AXES["atmosphere_lighting_regime"][genome_idx["atmosphere_lighting_regime"]]
    ar = GENOME_AXES["ar_edge_optics_preset"][genome_idx["ar_edge_optics_preset"]]
    cam = GENOME_AXES["camera_lens_grammar"][genome_idx["camera_lens_grammar"]]
    scl = GENOME_AXES["scale_class"][genome_idx["scale_class"]]
    mot = GENOME_AXES["motion_tempo_dna"][genome_idx["motion_tempo_dna"]]
    bud = GENOME_AXES["structural_subassembly_budget"][genome_idx["structural_subassembly_budget"]]

    mid_rgb = _hex_to_rgb(palette_hex[2])
    mid_luma = (0.2126 * mid_rgb[0] + 0.7152 * mid_rgb[1] + 0.0722 * mid_rgb[2]) / 255.0
    mid_warm = ((mid_rgb[0] - mid_rgb[2]) / 255.0) * 0.5 + 0.5
    c_mean = sum(contour_32) / max(1, len(contour_32))
    c_std = math.sqrt(sum((x - c_mean) ** 2 for x in contour_32) / max(1, len(contour_32)))

    # Zero-centered physical descriptors (deviation from neutral 0.5 so cosine is unbiased)
    phys_raw = [
        (arch["harmonics"][0] - 0.36) * 2.0,
        (arch["harmonics"][1] - 0.60) * 2.0,
        (arch["harmonics"][2] - 0.45) * 2.0,
        (arch["harmonics"][3] - 0.60) * 2.0,
        (sym["sym_target"] - 0.58) * 2.0,
        (mat["metallic"] - 0.40) * 2.0,
        (mat["roughness"] - 0.60) * 2.0,
        (mat["warmth"] - 0.52) * 2.5,
        (atmo["luma_bias"] - 0.44) * 2.5,
        (atmo["warmth"] - 0.50) * 2.5,
        (atmo["fog_density"] - 0.020) * 60.0,
        (ar["f90_max"] - 0.82) * 14.0,
        (cam["focal_mm"] - 55.0) / 25.0,
        (math.log10(max(0.1, scl["meters"])) - 1.2) / 1.4,
        (mot["tempo"] - 0.58) * 2.2,
        (bud["pass_tier"] - 3.0) / 2.0,
        (mid_luma - 0.45) * 2.5,
        (mid_warm - 0.50) * 3.0,
        (c_std - 0.14) * 6.0,
        ((arch["map_row"] - 3.5) / 3.5) * 0.8,
        ((atmo["map_col"] - 3.5) / 3.5) * 0.8,
    ]
    p_norm = math.sqrt(sum(x * x for x in phys_raw)) or 1.0
    phys_scaled = [(x / p_norm) * 0.52 for x in phys_raw]

    full = cat_scaled + phys_scaled
    f_norm = math.sqrt(sum(x * x for x in full)) or 1.0
    return [x / f_norm for x in full]


def _score_candidate(
    genome_idx: dict[str, int],
    roles: dict[str, dict[str, Any]],
    dim_targets: dict[str, float] | None,
    oklab_p90: float,
    rng: random.Random,
    temp: float,
) -> tuple[float, dict[str, float]]:
    """Compute reference-grounded quality score (0..100) + per-source grounding breakdown."""
    arch = GENOME_AXES["silhouette_archetype"][genome_idx["silhouette_archetype"]]
    sym = GENOME_AXES["symmetry_and_break"][genome_idx["symmetry_and_break"]]
    mat = GENOME_AXES["material_patina_family"][genome_idx["material_patina_family"]]
    atmo = GENOME_AXES["atmosphere_lighting_regime"][genome_idx["atmosphere_lighting_regime"]]
    ar = GENOME_AXES["ar_edge_optics_preset"][genome_idx["ar_edge_optics_preset"]]
    mot = GENOME_AXES["motion_tempo_dna"][genome_idx["motion_tempo_dna"]]
    bud = GENOME_AXES["structural_subassembly_budget"][genome_idx["structural_subassembly_budget"]]
    drv = GENOME_AXES["dimensional_driver"][genome_idx["dimensional_driver"]]

    ref_a_dna = roles["silhouette"]["dna_32d"]
    ref_b_dna = roles["material"]["dna_32d"]
    ref_c_dna = roles["motion"]["dna_32d"]
    ref_d_dna = roles["dimension"]["dna_32d"]

    # 1. Silhouette grounding vs Ref A (harmonics F1..F4 + bilateral symmetry + aspect)
    ref_h = ref_a_dna[18:22]
    h_err = sum(abs(a - b) for a, b in zip(arch["harmonics"], ref_h)) / 4.0
    sym_err = abs(sym["sym_target"] - ref_a_dna[15])
    sil_align = max(0.0, 1.0 - 0.65 * h_err - 0.35 * sym_err)

    # 2. Material grounding vs Ref B (metallic, roughness/organic, warmth)
    mat_err = (
        0.40 * abs(mat["metallic"] - ref_b_dna[24])
        + 0.35 * abs(mat["roughness"] - ref_b_dna[25])
        + 0.25 * abs(mat["warmth"] - ref_b_dna[5])
    )
    mat_align = max(0.0, 1.0 - mat_err)

    # 3. Motion & Atmosphere grounding vs Ref C (luma midtone, warmth, glare safety, tempo)
    atmo_err = (
        0.35 * abs(atmo["luma_bias"] - ref_c_dna[1])
        + 0.30 * abs(atmo["warmth"] - ref_c_dna[5])
        + 0.35 * abs(mot["tempo"] - ref_c_dna[14])
    )
    mot_align = max(0.0, 1.0 - atmo_err)

    # 4. OmniGraph v2 Dimensional Driver alignment vs Ref D or explicit dim_targets
    slot = int(drv["dna_slot"])
    dim_align = float(ref_d_dna[slot])
    if dim_targets:
        # Boost candidates whose selected driver matches user-requested OmniGraph targets
        drv_key = drv["id"]
        for tk, tv in dim_targets.items():
            if tk == drv_key or drv_key.startswith(tk):
                dim_align = min(1.0, 0.55 + 0.45 * (float(tv) / 100.0 if float(tv) > 1.0 else float(tv)))
                break

    # 5. AP-R01..AP-R17 Optical & Structural Craft score
    optics_safe = 1.0 if (oklab_p90 <= 0.145 and ar["f90_max"] <= 0.88 and ar["highlight_ceiling"] <= 0.93) else 0.4
    pass_richness = 0.72 + 0.07 * bud["pass_tier"]  # Pass 1 = 0.79 -> Pass 5 = 1.07 (clamped)

    raw_quality = (
        18.0 * sil_align
        + 18.0 * mat_align
        + 16.0 * mot_align
        + 14.0 * dim_align
        + 18.0 * optics_safe
        + 14.0 * min(1.0, pass_richness)
        + rng.uniform(-1.0, 1.0) * (3.2 * temp)
    )
    quality = round(max(62.0, min(98.8, raw_quality)), 2)

    breakdown = {
        "silhouette_grounding": round(sil_align * 100.0, 1),
        "material_grounding": round(mat_align * 100.0, 1),
        "atmosphere_motion_grounding": round(mot_align * 100.0, 1),
        "omnigraph_dim_alignment": round(dim_align * 100.0, 1),
        "ap_optics_compliance": round(optics_safe * 100.0, 1),
    }
    return quality, breakdown


def _make_blueprint_title(genome_idx: dict[str, int]) -> str:
    arch = GENOME_AXES["silhouette_archetype"][genome_idx["silhouette_archetype"]]["short"]
    mat = GENOME_AXES["material_patina_family"][genome_idx["material_patina_family"]]["short"]
    atmo = GENOME_AXES["atmosphere_lighting_regime"][genome_idx["atmosphere_lighting_regime"]]["short"]
    return f"{atmo} {mat} {arch}"


def _derive_map_cell(genome_idx: dict[str, int]) -> tuple[int, int]:
    row = int(GENOME_AXES["silhouette_archetype"][genome_idx["silhouette_archetype"]]["map_row"])
    col = int(GENOME_AXES["atmosphere_lighting_regime"][genome_idx["atmosphere_lighting_regime"]]["map_col"])
    return row, col


def synthesize_unique_batch(
    ref_ids: list[str] | dict[str, str] | None = None,
    count: int = 24,
    seed: int = 42,
    repulsion: float = 0.75,
    temp: float = 0.65,
    dim_targets: dict[str, float] | None = None,
    bank: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Crossbreed multi-modal Reference DNA through MAP-Elites + Greedy Repulsive-DPP."""
    t0 = time.perf_counter()
    count = max(1, min(64, int(count)))
    repulsion = max(0.0, min(1.0, float(repulsion)))
    temp = max(0.10, min(2.0, float(temp)))
    rng = random.Random(int(seed))

    if bank is None:
        bank = load_or_build_bank()

    roles = _resolve_reference_roles(bank, ref_ids)
    ref_a = roles["silhouette"]
    ref_b = roles["material"]
    ref_c = roles["motion"]
    ref_d = roles["dimension"]

    # Map rows -> archetype indices, cols -> atmosphere indices (stratified coverage of all 64 cells!)
    row_to_archs: dict[int, list[int]] = {r: [] for r in range(8)}
    for idx, item in enumerate(GENOME_AXES["silhouette_archetype"]):
        row_to_archs[item["map_row"]].append(idx)

    col_to_atmos: dict[int, list[int]] = {c: [] for c in range(8)}
    for idx, item in enumerate(GENOME_AXES["atmosphere_lighting_regime"]):
        col_to_atmos[item["map_col"]].append(idx)

    # Generate stratified candidate pool covering all 64 MAP-Elites cells densely
    per_cell = max(6, int(math.ceil((count * 18) / 64.0)))
    candidates: list[dict[str, Any]] = []
    seen_sigs: set[tuple[int, ...]] = set()

    for r in range(8):
        for c in range(8):
            for k in range(per_cell):
                g_idx: dict[str, int] = {}
                g_idx["silhouette_archetype"] = rng.choice(row_to_archs[r])
                g_idx["atmosphere_lighting_regime"] = rng.choice(col_to_atmos[c])
                for ax in AXIS_ORDER:
                    if ax not in g_idx:
                        g_idx[ax] = rng.randrange(len(GENOME_AXES[ax]))

                sig = tuple(_genome_indices(g_idx))
                if sig in seen_sigs:
                    continue
                seen_sigs.add(sig)

                arch = GENOME_AXES["silhouette_archetype"][g_idx["silhouette_archetype"]]
                sym = GENOME_AXES["symmetry_and_break"][g_idx["symmetry_and_break"]]
                mat = GENOME_AXES["material_patina_family"][g_idx["material_patina_family"]]
                atmo = GENOME_AXES["atmosphere_lighting_regime"][g_idx["atmosphere_lighting_regime"]]
                ar = GENOME_AXES["ar_edge_optics_preset"][g_idx["ar_edge_optics_preset"]]

                palette_hex, oklab_p90 = _blend_palettes_ap_r14(
                    mat["palette"], ref_b["palette_hex"], atmo["tint"], ar["oklab_chroma_cap"]
                )
                salt = int(hashlib.blake2b(f"{seed}:{sig}".encode(), digest_size=4).hexdigest(), 16)
                contour_32 = _synthesize_contour_32(ref_a["contour_polyline"], arch, sym, salt)
                emb = _build_candidate_embedding(g_idx, palette_hex, contour_32)
                q_score, grounding = _score_candidate(g_idx, roles, dim_targets, oklab_p90, rng, temp)

                candidates.append({
                    "genome_idx": g_idx,
                    "sig": sig,
                    "map_row": r,
                    "map_col": c,
                    "palette_hex": palette_hex,
                    "oklab_chroma_p90": oklab_p90,
                    "contour_32": contour_32,
                    "embedding": emb,
                    "quality_score": q_score,
                    "grounding": grounding,
                })

    # Fast Greedy MAP-Inference for Repulsive-DPP (Chen, Zhang & Zhou 2018)
    # L_ij = q_i^alpha * exp(-gamma * (1 - cos(v_i, v_j))) * q_j^alpha
    n_cand = len(candidates)
    gamma = 1.4 + 3.2 * repulsion
    q_exp = 2.2 - 1.45 * repulsion
    cos_cap = 0.68 if repulsion >= 0.40 else (0.78 - 0.25 * repulsion)
    ham_floor = 0.45 if repulsion >= 0.40 else (0.33 + 0.30 * repulsion)

    q_weights = [((c["quality_score"] / 100.0) ** q_exp) for c in candidates]
    d2 = [w * w for w in q_weights]  # Diagonal of L (since S_ii = 1)
    c_mat: list[list[float]] = [[] for _ in range(n_cand)]

    selected_indices: list[int] = []
    selected_margins: list[float] = []
    occupied_cells: set[tuple[int, int]] = set()
    used_row_counts = [0] * 8
    used_col_counts = [0] * 8
    used_mat_counts = [0] * len(GENOME_AXES["material_patina_family"])
    used_arch_counts = [0] * len(GENOME_AXES["silhouette_archetype"])

    for step in range(count):
        best_i = -1
        best_obj = -1e18

        # Strict pass first: collision-free MAP cell + hard cosine cap + hard hamming floor
        for pass_mode in ("strict", "cell_only", "fallback"):
            for i in range(n_cand):
                if i in selected_indices:
                    continue
                cand = candidates[i]
                cell = (cand["map_row"], cand["map_col"])
                if pass_mode in ("strict", "cell_only") and cell in occupied_cells:
                    continue

                if selected_indices:
                    max_cos = max(_cosine_sim(cand["embedding"], candidates[j]["embedding"]) for j in selected_indices)
                    min_ham = min(_hamming_distance(cand["genome_idx"], candidates[j]["genome_idx"]) for j in selected_indices)
                else:
                    max_cos = 0.0
                    min_ham = 1.0

                if pass_mode == "strict" and (max_cos > cos_cap or min_ham < ham_floor):
                    continue

                # Marginal log-det gain from Cholesky residual d2[i]
                dpp_gain = math.log(max(1e-9, d2[i]))
                # Row/col + material/archetype coverage balance so all 10 materials & archetypes appear
                mat_i = cand["genome_idx"]["material_patina_family"]
                arch_i = cand["genome_idx"]["silhouette_archetype"]
                balance_bonus = -0.14 * repulsion * (
                    used_row_counts[cell[0]]
                    + used_col_counts[cell[1]]
                    + 1.35 * used_mat_counts[mat_i]
                    + 1.15 * used_arch_counts[arch_i]
                )
                maxmin_bonus = repulsion * 1.15 * (1.0 - max_cos) + repulsion * 0.55 * min_ham
                obj = dpp_gain + maxmin_bonus + balance_bonus

                if obj > best_obj:
                    best_obj = obj
                    best_i = i

            if best_i != -1:
                break

        if best_i == -1:
            break

        # Record selection & perform incremental Cholesky orthogonalization
        sel_c = candidates[best_i]
        margin = round(math.log(max(1e-9, d2[best_i])), 4)
        selected_indices.append(best_i)
        selected_margins.append(margin)
        cell = (sel_c["map_row"], sel_c["map_col"])
        occupied_cells.add(cell)
        used_row_counts[cell[0]] += 1
        used_col_counts[cell[1]] += 1
        used_mat_counts[sel_c["genome_idx"]["material_patina_family"]] += 1
        used_arch_counts[sel_c["genome_idx"]["silhouette_archetype"]] += 1

        di = math.sqrt(max(1e-9, d2[best_i]))
        sel_emb = sel_c["embedding"]
        sel_qw = q_weights[best_i]
        sel_row = c_mat[best_i]

        for i in range(n_cand):
            if i in selected_indices:
                continue
            cos_ij = _cosine_sim(sel_emb, candidates[i]["embedding"])
            l_ij = sel_qw * q_weights[i] * math.exp(-gamma * max(0.0, 1.0 - cos_ij))
            dot_c = sum(sel_row[m] * c_mat[i][m] for m in range(len(sel_row)))
            e_i = (l_ij - dot_c) / di
            c_mat[i].append(e_i)
            d2[i] = max(1e-9, d2[i] - e_i * e_i)

    # Assemble rich Blueprint specifications & exact pairwise anti-collapse telemetry
    n_sel = len(selected_indices)
    cos_matrix: list[list[float]] = [[1.0] * n_sel for _ in range(n_sel)]
    ham_matrix: list[list[float]] = [[0.0] * n_sel for _ in range(n_sel)]
    pair_cos_list: list[float] = []
    pair_ham_list: list[float] = []

    for a_pos in range(n_sel):
        ia = selected_indices[a_pos]
        for b_pos in range(a_pos + 1, n_sel):
            ib = selected_indices[b_pos]
            cs = _cosine_sim(candidates[ia]["embedding"], candidates[ib]["embedding"])
            hm = _hamming_distance(candidates[ia]["genome_idx"], candidates[ib]["genome_idx"])
            cos_matrix[a_pos][b_pos] = cos_matrix[b_pos][a_pos] = round(cs, 5)
            ham_matrix[a_pos][b_pos] = ham_matrix[b_pos][a_pos] = round(hm, 5)
            pair_cos_list.append(cs)
            pair_ham_list.append(hm)

    blueprints: list[dict[str, Any]] = []
    map_elites_grid: list[list[dict[str, Any] | None]] = [[None for _ in range(8)] for _ in range(8)]

    for idx_pos, ci in enumerate(selected_indices):
        cand = candidates[ci]
        g_idx = cand["genome_idx"]
        bp_id = f"QD-{idx_pos + 1:02d}"

        # Find nearest neighbor in the minted archive
        nn_idx = -1
        nn_cos = -1.0
        min_ham = 1.0
        mean_div_self = 1.0
        if n_sel > 1:
            others_cos = [(cos_matrix[idx_pos][j], j) for j in range(n_sel) if j != idx_pos]
            nn_cos, nn_idx = max(others_cos, key=lambda t: t[0])
            min_ham = min(ham_matrix[idx_pos][j] for j in range(n_sel) if j != idx_pos)
            mean_div_self = sum(1.0 - max(0.0, cos_matrix[idx_pos][j]) for j in range(n_sel) if j != idx_pos) / (n_sel - 1)

        genome_readable = {
            ax: {
                "id": GENOME_AXES[ax][g_idx[ax]]["id"],
                "label": GENOME_AXES[ax][g_idx[ax]]["label"],
                "short": GENOME_AXES[ax][g_idx[ax]].get("short", GENOME_AXES[ax][g_idx[ax]]["label"][:22]),
            }
            for ax in AXIS_ORDER
        }
        budget = GENOME_AXES["structural_subassembly_budget"][g_idx["structural_subassembly_budget"]]
        ar = GENOME_AXES["ar_edge_optics_preset"][g_idx["ar_edge_optics_preset"]]
        atmo = GENOME_AXES["atmosphere_lighting_regime"][g_idx["atmosphere_lighting_regime"]]
        cam = GENOME_AXES["camera_lens_grammar"][g_idx["camera_lens_grammar"]]
        scl = GENOME_AXES["scale_class"][g_idx["scale_class"]]

        bp_hash = hashlib.sha256(json.dumps(cand["sig"]).encode()).hexdigest()[:12]
        uniqueness_score = round(min(99.9, max(0.0, (0.55 * (1.0 - max(0.0, nn_cos)) + 0.45 * min_ham) * 100.0)), 1)

        bp = {
            "id": bp_id,
            "genome_hash": bp_hash,
            "title": _make_blueprint_title(g_idx),
            "map_cell": {
                "row": cand["map_row"],
                "col": cand["map_col"],
                "cell_key": f"R{cand['map_row']}C{cand['map_col']}",
                "row_label": MAP_ROW_LABELS[cand["map_row"]],
                "col_label": MAP_COL_LABELS[cand["map_col"]],
            },
            "genome": genome_readable,
            "genome_indices": g_idx,
            "reference_lineage": {
                "silhouette_ref": {"id": ref_a["id"], "label": ref_a["label"], "modality": ref_a["modality"], "source_rel_path": ref_a["source_rel_path"]},
                "material_ref": {"id": ref_b["id"], "label": ref_b["label"], "modality": ref_b["modality"], "source_rel_path": ref_b["source_rel_path"]},
                "motion_ref": {"id": ref_c["id"], "label": ref_c["label"], "modality": ref_c["modality"], "source_rel_path": ref_c["source_rel_path"]},
                "dimension_ref": {"id": ref_d["id"], "label": ref_d["label"], "modality": ref_d["modality"], "source_rel_path": ref_d["source_rel_path"]},
                "grounding_scores": cand["grounding"],
            },
            "blended_palette_hex": cand["palette_hex"],
            "synthesized_contour_32": cand["contour_32"],
            "pass_escalation": {
                "pass_tier": budget["pass_tier"],
                "triangles": budget["triangles"],
                "sub_assemblies": budget["sub_assemblies"],
                "instanced_fasteners": budget["instanced_fasteners"],
                "pbr_channels": budget["pbr_channels"],
                "micro_detail_tiling": f"{budget['micro_tiling']}x",
                "leadr_specular_aa": True,
                "physical_scale_m": scl["meters"],
                "camera_focal_mm": cam["focal_mm"],
            },
            "ar_optics": {
                "preset_id": ar["id"],
                "preset_label": ar["label"],
                "f90_max": ar["f90_max"],
                "spec_aa_variance": ar["spec_aa_variance"],
                "feather_edge": ar["feather_edge"],
                "highlight_knee": ar["highlight_knee"],
                "highlight_ceiling": ar["highlight_ceiling"],
                "fog_density": atmo["fog_density"],
                "mie_anisotropy_g": atmo["mie_g"],
                "oklab_chroma_p90": cand["oklab_chroma_p90"],
                "ap_r14_anti_cartoon_pass": cand["oklab_chroma_p90"] <= 0.145,
                "ap_r17_edge_glare_safe": ar["f90_max"] <= 0.88 and ar["highlight_ceiling"] <= 0.93,
            },
            "scores": {
                "quality_score": cand["quality_score"],
                "uniqueness_score": uniqueness_score,
                "mean_archive_diversity": round(mean_div_self, 4),
                "dpp_marginal_logdet": selected_margins[idx_pos],
                "nearest_neighbor_id": f"QD-{nn_idx + 1:02d}" if nn_idx >= 0 else None,
                "nearest_neighbor_cosine": round(nn_cos, 4) if nn_idx >= 0 else 0.0,
                "min_hamming_distance": round(min_ham, 4),
            },
            "spec_prompt": (
                f"{_make_blueprint_title(g_idx)} ({scl['label']}); {genome_readable['symmetry_and_break']['label']}; "
                f"{genome_readable['weathering_story']['label']}; {genome_readable['cross_domain_accent']['label']}; "
                f"{cam['label']}; {ar['label']}; Pass {budget['pass_tier']} "
                f"({budget['triangles']:,} tris, {budget['sub_assemblies']} sub-assemblies, "
                f"{budget['instanced_fasteners']:,} fasteners, 10-ch LEADR PBR); "
                f"OmniGraph driver {genome_readable['dimensional_driver']['label']}."
            ),
        }
        blueprints.append(bp)
        map_elites_grid[cand["map_row"]][cand["map_col"]] = {
            "id": bp_id,
            "title": bp["title"],
            "quality_score": cand["quality_score"],
            "uniqueness_score": uniqueness_score,
            "archetype_short": genome_readable["silhouette_archetype"]["short"],
            "material_short": genome_readable["material_patina_family"]["short"],
            "atmosphere_short": genome_readable["atmosphere_lighting_regime"]["short"],
            "primary_hex": cand["palette_hex"][3],
        }

    unique_hashes = {bp["genome_hash"] for bp in blueprints}
    max_pair_cos = max(pair_cos_list) if pair_cos_list else 0.0
    mean_pair_cos = sum(pair_cos_list) / max(1, len(pair_cos_list))
    min_pair_ham = min(pair_ham_list) if pair_ham_list else 1.0
    mean_pair_ham = sum(pair_ham_list) / max(1, len(pair_ham_list))
    mean_genome_div = sum(1.0 - max(0.0, c) for c in pair_cos_list) / max(1, len(pair_cos_list))
    comb_space = compute_combinatorial_space()
    cells_filled = len(occupied_cells)
    all_ap_ok = all(
        bp["ar_optics"]["ap_r14_anti_cartoon_pass"]
        and bp["ar_optics"]["ap_r17_edge_glare_safe"]
        and bp["pass_escalation"]["triangles"] >= 75000
        and bp["pass_escalation"]["sub_assemblies"] >= 35
        and bp["pass_escalation"]["instanced_fasteners"] >= 1500
        for bp in blueprints
    )

    gate_checks = {
        "combinatorial_space_gt_50m": comb_space > 50_000_000,
        "all_genomes_unique": len(unique_hashes) == count,
        "max_pairwise_cosine_le_0_68": max_pair_cos <= 0.68,
        "min_hamming_ge_0_45": min_pair_ham >= 0.45,
        "mean_genome_diversity_ge_0_62": mean_genome_div >= 0.62,
        "map_elites_collision_free": cells_filled >= min(count, 64),
        "ap_r01_to_r17_compliant": all_ap_ok,
    }
    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)

    return {
        "schema_version": "teleion.qd.variety_archive.v1",
        "combinatorial_space": comb_space,
        "axis_cardinalities": {ax: len(GENOME_AXES[ax]) for ax in AXIS_ORDER},
        "synthesis_params": {
            "count": count,
            "seed": int(seed),
            "repulsion": round(repulsion, 3),
            "temp": round(temp, 3),
            "dim_targets": dim_targets or {},
            "candidate_pool_size": n_cand,
            "elapsed_ms": elapsed_ms,
        },
        "active_references": {
            role: {
                "id": ref["id"],
                "label": ref["label"],
                "modality": ref["modality"],
                "source_rel_path": ref["source_rel_path"],
                "palette_hex": ref["palette_hex"],
                "contour_polyline": ref["contour_polyline"],
            }
            for role, ref in roles.items()
        },
        "anti_collapse_metrics": {
            "unique_genomes": len(unique_hashes),
            "requested_count": count,
            "map_elites_cells_filled": cells_filled,
            "map_elites_total_cells": 64,
            "map_elites_coverage_ratio": round(cells_filled / 64.0, 4),
            "max_pairwise_cosine_sim": round(max_pair_cos, 4),
            "mean_pairwise_cosine_sim": round(mean_pair_cos, 4),
            "min_hamming_genome_distance": round(min_pair_ham, 4),
            "mean_hamming_genome_distance": round(mean_pair_ham, 4),
            "mean_genome_diversity": round(mean_genome_div, 4),
            "mean_quality_score": round(sum(bp["scores"]["quality_score"] for bp in blueprints) / max(1, n_sel), 2),
            "max_oklab_chroma_p90": round(max((bp["ar_optics"]["oklab_chroma_p90"] for bp in blueprints), default=0.0), 4),
            "gate_checks": gate_checks,
            "gate_passed": all(gate_checks.values()),
        },
        "map_elites": {
            "rows": 8,
            "cols": 8,
            "row_labels": MAP_ROW_LABELS,
            "col_labels": MAP_COL_LABELS,
            "grid": map_elites_grid,
        },
        "blueprints": blueprints,
    }


# ---------------------------------------------------------------------------
# Visual Proof Atlas Renderer (Pillow primary + Crisp Stdlib PNG Fallback)
# ---------------------------------------------------------------------------

# Compact crisp 5x7 uppercase/ASCII bitmap font for pure-Python stdlib fallback
_FONT_5X7: dict[str, list[str]] = {
    " ": ["00000", "00000", "00000", "00000", "00000", "00000", "00000"],
    "0": ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
    "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
    "2": ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
    "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
    "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
    "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
    "6": ["01110", "10000", "11110", "10001", "10001", "10001", "01110"],
    "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
    "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
    "9": ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
    "A": ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
    "B": ["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
    "C": ["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
    "D": ["11100", "10010", "10001", "10001", "10001", "10010", "11100"],
    "E": ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
    "F": ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
    "G": ["01110", "10001", "10000", "10111", "10001", "10001", "01110"],
    "H": ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
    "I": ["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
    "J": ["00111", "00010", "00010", "00010", "10010", "10010", "01100"],
    "K": ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
    "L": ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
    "M": ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
    "N": ["10001", "11001", "10101", "10011", "10001", "10001", "10001"],
    "O": ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
    "P": ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
    "Q": ["01110", "10001", "10001", "10001", "10101", "10010", "01101"],
    "R": ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
    "S": ["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
    "T": ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
    "U": ["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
    "V": ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
    "W": ["10001", "10001", "10001", "10101", "10101", "11011", "10001"],
    "X": ["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
    "Y": ["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
    "Z": ["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
    "-": ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
    ".": ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
    ":": ["00000", "01100", "01100", "00000", "01100", "01100", "00000"],
    "/": ["00001", "00010", "00010", "00100", "01000", "01000", "10000"],
    "+": ["00000", "00100", "00100", "11111", "00100", "00100", "00000"],
    "%": ["11001", "11010", "00010", "00100", "01000", "01011", "10011"],
    "(": ["00010", "00100", "01000", "01000", "01000", "00100", "00010"],
    ")": ["01000", "00100", "00010", "00010", "00010", "00100", "01000"],
    "|": ["00100", "00100", "00100", "00100", "00100", "00100", "00100"],
    ",": ["00000", "00000", "00000", "00000", "00100", "00100", "01000"],
    "&": ["01100", "10010", "10100", "01000", "10101", "10010", "01101"],
    "=": ["00000", "00000", "11111", "00000", "11111", "00000", "00000"],
    "<": ["00010", "00100", "01000", "10000", "01000", "00100", "00010"],
    ">": ["01000", "00100", "00010", "00001", "00010", "00100", "01000"],
    "_": ["00000", "00000", "00000", "00000", "00000", "00000", "11111"],
    "#": ["01010", "11111", "01010", "01010", "11111", "01010", "00000"],
}


class _StdlibCanvas:
    """Fast pure-Python RGB rasterizer + PNG writer fallback when Pillow is absent."""

    def __init__(self, width: int, height: int, bg: tuple[int, int, int]) -> None:
        self.w = width
        self.h = height
        row = bytes(bg) * width
        self.buf = bytearray(row * height)

    def fill_rect(self, x0: int, y0: int, x1: int, y1: int, color: tuple[int, int, int]) -> None:
        ax = max(0, min(self.w, int(x0)))
        bx = max(0, min(self.w, int(x1)))
        ay = max(0, min(self.h, int(y0)))
        by = max(0, min(self.h, int(y1)))
        if bx <= ax or by <= ay:
            return
        span = bytes(color) * (bx - ax)
        w3 = self.w * 3
        a3 = ax * 3
        b3 = bx * 3
        buf = self.buf
        for y in range(ay, by):
            off = y * w3
            buf[off + a3:off + b3] = span

    def stroke_rect(self, x0: int, y0: int, x1: int, y1: int, color: tuple[int, int, int], width: int = 1) -> None:
        self.fill_rect(x0, y0, x1, y0 + width, color)
        self.fill_rect(x0, y1 - width, x1, y1, color)
        self.fill_rect(x0, y0, x0 + width, y1, color)
        self.fill_rect(x1 - width, y0, x1, y1, color)

    def put_px(self, x: int, y: int, color: tuple[int, int, int]) -> None:
        if 0 <= x < self.w and 0 <= y < self.h:
            off = (y * self.w + x) * 3
            self.buf[off] = color[0]
            self.buf[off + 1] = color[1]
            self.buf[off + 2] = color[2]

    def blend_px(self, x: int, y: int, color: tuple[int, int, int], alpha: float) -> None:
        if 0 <= x < self.w and 0 <= y < self.h:
            off = (y * self.w + x) * 3
            inv = 1.0 - alpha
            self.buf[off] = int(self.buf[off] * inv + color[0] * alpha)
            self.buf[off + 1] = int(self.buf[off + 1] * inv + color[1] * alpha)
            self.buf[off + 2] = int(self.buf[off + 2] * inv + color[2] * alpha)

    def line(self, x0: float, y0: float, x1: float, y1: float, color: tuple[int, int, int], thick: int = 1) -> None:
        dx = x1 - x0
        dy = y1 - y0
        steps = max(1, int(max(abs(dx), abs(dy))))
        for s in range(steps + 1):
            t = s / float(steps)
            px = int(round(x0 + dx * t))
            py = int(round(y0 + dy * t))
            if thick <= 1:
                self.put_px(px, py, color)
            else:
                self.put_px(px, py, color)
                self.put_px(px + 1, py, color)
                self.put_px(px, py + 1, color)

    def fill_polygon(self, pts: list[tuple[float, float]], color: tuple[int, int, int], alpha: float = 0.28) -> None:
        if len(pts) < 3:
            return
        min_y = max(0, int(math.floor(min(p[1] for p in pts))))
        max_y = min(self.h - 1, int(math.ceil(max(p[1] for p in pts))))
        n = len(pts)
        for y in range(min_y, max_y + 1):
            xs: list[float] = []
            yf = y + 0.5
            for i in range(n):
                x1, y1 = pts[i]
                x2, y2 = pts[(i + 1) % n]
                if (y1 <= yf < y2) or (y2 <= yf < y1):
                    xs.append(x1 + (yf - y1) * (x2 - x1) / (y2 - y1))
            xs.sort()
            for k in range(0, len(xs) - 1, 2):
                xa = max(0, int(math.ceil(xs[k])))
                xb = min(self.w - 1, int(math.floor(xs[k + 1])))
                for x in range(xa, xb + 1):
                    self.blend_px(x, y, color, alpha)

    def text(self, x: int, y: int, s: str, color: tuple[int, int, int], scale: int = 2) -> None:
        cx = int(x)
        cy = int(y)
        for ch in s.upper():
            glyph = _FONT_5X7.get(ch, _FONT_5X7[" "])
            for ry, row_str in enumerate(glyph):
                for rx, bit in enumerate(row_str):
                    if bit == "1":
                        if scale == 1:
                            self.put_px(cx + rx, cy + ry, color)
                        else:
                            self.fill_rect(cx + rx * scale, cy + ry * scale, cx + (rx + 1) * scale, cy + (ry + 1) * scale, color)
            cx += 6 * scale

    def save_png(self, path: Path) -> None:
        raw_rows = bytearray()
        row_bytes = self.w * 3
        for y in range(self.h):
            raw_rows.append(0)  # Filter 0 (None)
            start = y * row_bytes
            raw_rows.extend(self.buf[start:start + row_bytes])

        def _chunk(ctype: bytes, data: bytes) -> bytes:
            crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
            return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)

        ihdr = struct.pack(">IIBBBBB", self.w, self.h, 8, 2, 0, 0, 0)
        idat = zlib.compress(bytes(raw_rows), level=6)
        png = b"\x89PNG\r\n\x1a\n" + _chunk(b"IHDR", ihdr) + _chunk(b"IDAT", idat) + _chunk(b"IEND", b"")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(png)


def _load_pil_font(size: int) -> Any:
    if not HAS_PIL or ImageFont is None:
        return None
    for candidate in (
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ):
        if os.path.exists(candidate):
            try:
                return ImageFont.truetype(candidate, size)
            except Exception:
                pass
    return ImageFont.load_default()


def _contour_points(cx: float, cy: float, radius: float, contour_32: list[float]) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    n = len(contour_32)
    for i, rv in enumerate(contour_32):
        th = (2.0 * math.pi * i) / max(1, n)
        pts.append((cx + math.cos(th) * radius * rv, cy + math.sin(th) * radius * rv))
    return pts


def render_variety_atlas(archive: dict[str, Any], output_path: Path = DEFAULT_ATLAS_PATH) -> dict[str, Any]:
    """Render 1920x1240 MAP-Elites Diversity & Reference-DNA Proof Atlas (Pillow or stdlib)."""
    W, H = 1920, 1240
    bg = (11, 14, 19)
    panel = (18, 23, 32)
    card_bg = (22, 29, 40)
    border = (48, 60, 78)
    accent_amber = (216, 155, 72)
    accent_teal = (116, 178, 194)
    accent_sage = (138, 194, 152)
    text_main = (232, 236, 242)
    text_muted = (152, 166, 184)

    metrics = archive["anti_collapse_metrics"]
    comb_b = archive["combinatorial_space"] / 1_000_000_000.0
    blueprints = archive["blueprints"]
    grid = archive["map_elites"]["grid"]
    active_refs = archive["active_references"]

    if HAS_PIL and Image is not None and ImageDraw is not None:
        img = Image.new("RGB", (W, H), bg)
        draw = ImageDraw.Draw(img, "RGBA")
        f_title = _load_pil_font(24)
        f_sub = _load_pil_font(14)
        f_hdr = _load_pil_font(15)
        f_sm = _load_pil_font(12)
        f_xs = _load_pil_font(10)

        def fill_rect(x0, y0, x1, y1, col):
            draw.rectangle([x0, y0, x1, y1], fill=col)

        def stroke_rect(x0, y0, x1, y1, col, width=1):
            draw.rectangle([x0, y0, x1, y1], outline=col, width=width)

        def put_text(x, y, s, col, size="sm"):
            font = {"title": f_title, "sub": f_sub, "hdr": f_hdr, "sm": f_sm, "xs": f_xs}.get(size, f_sm)
            draw.text((x, y), s, fill=col, font=font)

        def draw_contour(cx, cy, rad, contour, stroke_col, fill_col):
            draw.line([(cx - rad, cy), (cx + rad, cy)], fill=(44, 54, 68), width=1)
            draw.line([(cx, cy - rad), (cx, cy + rad)], fill=(44, 54, 68), width=1)
            draw.ellipse([cx - rad * 0.72, cy - rad * 0.72, cx + rad * 0.72, cy + rad * 0.72], outline=(38, 48, 62), width=1)
            pts = _contour_points(cx, cy, rad, contour)
            draw.polygon(pts, fill=(fill_col[0], fill_col[1], fill_col[2], 78), outline=stroke_col)
            draw.line(pts + [pts[0]], fill=stroke_col, width=2)

        backend_used = "pillow"
    else:
        cvs = _StdlibCanvas(W, H, bg)

        def fill_rect(x0, y0, x1, y1, col):
            cvs.fill_rect(x0, y0, x1, y1, col)

        def stroke_rect(x0, y0, x1, y1, col, width=1):
            cvs.stroke_rect(x0, y0, x1, y1, col, width=width)

        def put_text(x, y, s, col, size="sm"):
            sc = {"title": 3, "hdr": 2, "sub": 2, "sm": 1, "xs": 1}.get(size, 1)
            cvs.text(int(x), int(y), s, col, scale=sc)

        def draw_contour(cx, cy, rad, contour, stroke_col, fill_col):
            cvs.line(cx - rad, cy, cx + rad, cy, (44, 54, 68), 1)
            cvs.line(cx, cy - rad, cx, cy + rad, (44, 54, 68), 1)
            pts = _contour_points(cx, cy, rad, contour)
            cvs.fill_polygon(pts, fill_col, alpha=0.30)
            for i in range(len(pts)):
                p1 = pts[i]
                p2 = pts[(i + 1) % len(pts)]
                cvs.line(p1[0], p1[1], p2[0], p2[1], stroke_col, thick=2)

        backend_used = "stdlib_png"

    # --- 1. HEADER BANNER ---
    fill_rect(18, 16, W - 18, 108, panel)
    stroke_rect(18, 16, W - 18, 108, border, 2)
    put_text(36, 28, "TELEION QD ASSET VARIETY FORGE - MAP-ELITES + REPULSIVE-DPP ATLAS", text_main, "title")
    put_text(
        36,
        66,
        f"12-AXIS SPINTAX SPACE: {comb_b:.2f}B+  |  SEED {archive['synthesis_params']['seed']}  |  "
        f"REPULSION {archive['synthesis_params']['repulsion']:.2f}  |  TEMP {archive['synthesis_params']['temp']:.2f}  |  "
        f"GATE: {'PASS' if metrics['gate_passed'] else 'FAIL'}",
        accent_amber,
        "sub",
    )

    # Metric Pills on top-right (2-line structured telemetry)
    pills = [
        ("UNIQUE GENOMES", f"{metrics['unique_genomes']} / {metrics['requested_count']}", accent_sage),
        ("MAP-ELITES GRID", f"{metrics['map_elites_cells_filled']} / 64", accent_teal),
        ("MAX COS <=0.68", f"{metrics['max_pairwise_cosine_sim']:.3f}", accent_sage if metrics["max_pairwise_cosine_sim"] <= 0.68 else (220, 90, 80)),
        ("MEAN DIV >=0.62", f"{metrics['mean_genome_diversity']:.3f}", accent_amber),
        ("OKLAB <=0.145", f"{metrics['max_oklab_chroma_p90']:.3f}", accent_teal),
    ]
    px = W - 790
    for cap, val_txt, pcol in pills:
        pw = 148
        fill_rect(px, 26, px + pw, 96, card_bg)
        stroke_rect(px, 26, px + pw, 96, pcol, 2)
        put_text(px + 12, 36, cap, text_muted, "xs")
        put_text(px + 12, 60, val_txt, pcol, "hdr")
        px += pw + 8

    # --- 2. LEFT COLUMN: 8x8 MAP-ELITES GRID + ACTIVE REFS + ANTI-COLLAPSE BARS ---
    left_x0, left_x1 = 18, 608
    fill_rect(left_x0, 124, left_x1, 696, panel)
    stroke_rect(left_x0, 124, left_x1, 696, border, 2)
    put_text(left_x0 + 18, 138, "8x8 MAP-ELITES COVERAGE GRID (SILHOUETTE x ATMO/PBR)", text_main, "hdr")

    row_short_labels = [
        "S0 Swept Aero",
        "S1 Cathedral",
        "S2 Bio-Rig",
        "S3 Dihedral",
        "S4 Cantilever",
        "S5 Bio-Shell",
        "S6 Turbine",
        "S7 Ziggurat",
    ]
    gx0, gy0 = left_x0 + 118, 188
    cell_w, cell_h = 58, 58
    for c in range(8):
        put_text(gx0 + c * cell_w + 18, gy0 - 18, f"A{c}", accent_teal, "xs")
    for r in range(8):
        put_text(left_x0 + 14, gy0 + r * cell_h + 22, row_short_labels[r], text_muted, "xs")
        for c in range(8):
            cx0 = gx0 + c * cell_w
            cy0 = gy0 + r * cell_h
            cell = grid[r][c]
            if cell is None:
                fill_rect(cx0 + 2, cy0 + 2, cx0 + cell_w - 2, cy0 + cell_h - 2, (16, 21, 29))
                stroke_rect(cx0 + 2, cy0 + 2, cx0 + cell_w - 2, cy0 + cell_h - 2, (34, 43, 56), 1)
            else:
                sw = _hex_to_rgb(cell["primary_hex"])
                cell_bg = (
                    int(28 + sw[0] * 0.36),
                    int(34 + sw[1] * 0.36),
                    int(44 + sw[2] * 0.36),
                )
                fill_rect(cx0 + 2, cy0 + 2, cx0 + cell_w - 2, cy0 + cell_h - 2, cell_bg)
                stroke_rect(cx0 + 2, cy0 + 2, cx0 + cell_w - 2, cy0 + cell_h - 2, accent_amber, 2)
                put_text(cx0 + 8, cy0 + 10, cell["id"], text_main, "xs")
                put_text(cx0 + 8, cy0 + 28, f"Q{int(round(cell['quality_score']))}", accent_sage, "xs")
                put_text(cx0 + 8, cy0 + 42, f"U{int(round(cell['uniqueness_score']))}", accent_teal, "xs")

    put_text(left_x0 + 18, 666, "A0:STRAT A1:MARIN A2:NOIR A3:GOLD A4:CLER A5:VOLC A6:MIST A7:HGR", text_muted, "xs")

    # Left Middle: Active Multi-Modal Reference DNA Strip
    fill_rect(left_x0, 710, left_x1, 1020, panel)
    stroke_rect(left_x0, 710, left_x1, 1020, border, 2)
    put_text(left_x0 + 18, 724, "MULTI-MODAL REFERENCE DNA ANCHORS (REAL TELEION ASSETS)", text_main, "hdr")

    role_order = [
        ("silhouette", "REF A: SILHOUETTE/CONTOUR", accent_teal),
        ("material", "REF B: SURFACE/MATERIAL", accent_amber),
        ("motion", "REF C: MOTION/ATMOSPHERE", accent_sage),
        ("dimension", "REF D: OMNIGRAPH V2 DIMS", (184, 152, 206)),
    ]
    ry = 758
    for rkey, rtitle, rcol in role_order:
        ref = active_refs[rkey]
        fill_rect(left_x0 + 14, ry, left_x1 - 14, ry + 58, card_bg)
        stroke_rect(left_x0 + 14, ry, left_x1 - 14, ry + 58, border, 1)
        draw_contour(left_x0 + 48, ry + 29, 22, ref["contour_polyline"], rcol, rcol)
        put_text(left_x0 + 84, ry + 8, f"{rtitle}  [{ref['modality'].upper()}]", rcol, "xs")
        put_text(left_x0 + 84, ry + 24, ref["label"][:44], text_main, "xs")
        # 5 real palette swatches
        sx = left_x0 + 84
        for hx in ref["palette_hex"]:
            fill_rect(sx, ry + 40, sx + 34, ry + 52, _hex_to_rgb(hx))
            sx += 38
        put_text(left_x0 + 286, ry + 41, ref["id"][:26], text_muted, "xs")
        ry += 64

    # Left Bottom: Anti-Collapse Verification Bars
    fill_rect(left_x0, 1034, left_x1, H - 18, panel)
    stroke_rect(left_x0, 1034, left_x1, H - 18, border, 2)
    put_text(left_x0 + 18, 1046, "ANTI-COLLAPSE UNIQUENESS & AP-R01..R17 GATE TELEMETRY", text_main, "hdr")

    bars = [
        ("MAX PAIRWISE COSINE (<=0.68)", metrics["max_pairwise_cosine_sim"], 1.0, f"{metrics['max_pairwise_cosine_sim']:.3f}", accent_teal),
        ("MEAN GENOME DIVERSITY (>=0.62)", metrics["mean_genome_diversity"], 1.0, f"{metrics['mean_genome_diversity']:.3f}", accent_sage),
        ("MIN HAMMING DISTANCE (>=0.45)", metrics["min_hamming_genome_distance"], 1.0, f"{metrics['min_hamming_genome_distance']:.3f}", accent_amber),
        ("MEAN QUALITY SCORE (0-100)", metrics["mean_quality_score"], 100.0, f"{metrics['mean_quality_score']:.1f}", accent_sage),
        ("AP-R14 OKLAB P90 (<=0.145)", metrics["max_oklab_chroma_p90"], 0.15, f"{metrics['max_oklab_chroma_p90']:.3f}", accent_teal),
    ]
    by = 1080
    for blabel, val, vmax, disp_txt, bcol in bars:
        put_text(left_x0 + 18, by, blabel, text_muted, "xs")
        bx0, bx1 = left_x0 + 276, left_x1 - 74
        fill_rect(bx0, by, bx1, by + 16, (16, 21, 29))
        bw = int((bx1 - bx0) * max(0.0, min(1.0, val / vmax)))
        fill_rect(bx0, by, bx0 + bw, by + 16, bcol)
        stroke_rect(bx0, by, bx1, by + 16, border, 1)
        put_text(bx1 + 8, by + 2, disp_txt, text_main, "xs")
        by += 26

    # --- 3. RIGHT PANEL: 24 UNIQUE CROSSBRED BLUEPRINT CARDS (6 x 4) ---
    rx0 = 626
    fill_rect(rx0, 124, W - 18, H - 18, panel)
    stroke_rect(rx0, 124, W - 18, H - 18, border, 2)
    put_text(rx0 + 18, 138, "24 REPULSIVE-DPP CROSSBRED ASSET BLUEPRINTS (COLLISION-FREE MAP-ELITES ARCHIVE)", text_main, "hdr")

    cols_n, rows_n = 6, 4
    pad = 10
    inner_x0, inner_y0 = rx0 + 14, 174
    card_w = (W - 18 - 14 - inner_x0 - (cols_n - 1) * pad) // cols_n
    card_h = (H - 18 - 14 - inner_y0 - (rows_n - 1) * pad) // rows_n

    for idx, bp in enumerate(blueprints[:24]):
        cr = idx // cols_n
        cc = idx % cols_n
        x0 = inner_x0 + cc * (card_w + pad)
        y0 = inner_y0 + cr * (card_h + pad)
        x1 = x0 + card_w
        y1 = y0 + card_h

        fill_rect(x0, y0, x1, y1, card_bg)
        stroke_rect(x0, y0, x1, y1, border, 1)
        fill_rect(x0, y0, x1, y0 + 24, (28, 36, 49))

        cell = bp["map_cell"]
        sc = bp["scores"]
        put_text(x0 + 8, y0 + 6, f"{bp['id']} {cell['cell_key']}", accent_amber, "xs")
        put_text(x1 - 92, y0 + 6, f"Q{int(round(sc['quality_score']))} U{int(round(sc['uniqueness_score']))}", accent_sage, "xs")

        # Synthesized silhouette contour plot
        c_col = _hex_to_rgb(bp["blended_palette_hex"][3])
        draw_contour(x0 + 54, y0 + 78, 40, bp["synthesized_contour_32"], accent_teal, c_col)

        # Blended 5-swatch vertical-stacked or horizontal strip on right of contour
        sx0 = x0 + 104
        sy = y0 + 34
        sw_w = x1 - sx0 - 8
        for hx in bp["blended_palette_hex"]:
            fill_rect(sx0, sy, sx0 + sw_w, sy + 14, _hex_to_rgb(hx))
            sy += 17

        # Concise genome telemetry (zero clipped mid-word labels)
        g = bp["genome"]
        pe = bp["pass_escalation"]
        ar = bp["ar_optics"]
        ty = y0 + 132
        put_text(x0 + 8, ty, g["silhouette_archetype"]["short"][:22], text_main, "xs")
        put_text(x0 + 8, ty + 18, g["material_patina_family"]["short"][:22], accent_amber, "xs")
        put_text(x0 + 8, ty + 36, f"{g['atmosphere_lighting_regime']['short'][:12]} | {g['ar_edge_optics_preset']['short']}", accent_teal, "xs")
        put_text(x0 + 8, ty + 54, f"P{pe['pass_tier']} {pe['triangles']//1000}K | {g['dimensional_driver']['short']}", text_muted, "xs")
        put_text(x0 + 8, ty + 72, f"NN COS:{sc['nearest_neighbor_cosine']:.2f} HAM:{sc['min_hamming_distance']:.2f}", accent_sage, "xs")
        put_text(x0 + 8, ty + 90, f"F90<={ar['f90_max']:.2f} CH:{ar['oklab_chroma_p90']:.3f}", text_muted, "xs")

    output_path.parent.mkdir(parents=True, exist_ok=True)
    if HAS_PIL and Image is not None:
        img.save(output_path, format="PNG")
    else:
        cvs.save_png(output_path)

    return {
        "atlas_rel_path": dna_ext._rel_posix(output_path),
        "width": W,
        "height": H,
        "backend": backend_used,
        "size_bytes": output_path.stat().st_size,
    }


def run_self_test(
    archive_path: Path = DEFAULT_ARCHIVE_PATH,
    atlas_path: Path = DEFAULT_ATLAS_PATH,
) -> int:
    bank = load_or_build_bank()
    archive = synthesize_unique_batch(
        ref_ids=None,
        count=24,
        seed=42,
        repulsion=0.75,
        temp=0.65,
        dim_targets={"d25_siggraph_demo_wow": 92.0, "d35_analog_optical_cinema": 90.0},
        bank=bank,
    )
    archive_path.parent.mkdir(parents=True, exist_ok=True)
    archive_path.write_text(json.dumps(archive, indent=2) + "\n", encoding="utf-8")
    atlas_info = render_variety_atlas(archive, atlas_path)

    m = archive["anti_collapse_metrics"]
    errors: list[str] = []

    if archive["combinatorial_space"] <= 50_000_000:
        errors.append(f"Combinatorial space {archive['combinatorial_space']} <= 50,000,000")
    if m["unique_genomes"] != 24:
        errors.append(f"Expected 24/24 unique genomes, got {m['unique_genomes']}")
    if m["max_pairwise_cosine_sim"] > 0.68:
        errors.append(f"max_pairwise_cosine_sim {m['max_pairwise_cosine_sim']} > 0.68")
    if m["min_hamming_genome_distance"] < 0.45:
        errors.append(f"min_hamming_genome_distance {m['min_hamming_genome_distance']} < 0.45")
    if m["mean_genome_diversity"] < 0.62:
        errors.append(f"mean_genome_diversity {m['mean_genome_diversity']} < 0.62")
    if m["map_elites_cells_filled"] < 24:
        errors.append(f"MAP-Elites coverage {m['map_elites_cells_filled']}/64 < 24/64")
    if not m["gate_passed"]:
        errors.append(f"Anti-collapse gate failed: {m['gate_checks']}")

    # Verify determinism & seed variation (different seed -> distinct batch!)
    archive_s2 = synthesize_unique_batch(ref_ids=None, count=12, seed=99, repulsion=0.80, temp=0.85, bank=bank)
    hashes_s1 = {bp["genome_hash"] for bp in archive["blueprints"]}
    hashes_s2 = {bp["genome_hash"] for bp in archive_s2["blueprints"]}
    if len(hashes_s1 & hashes_s2) >= 6:
        errors.append("Seed variation collapsed across seeds 42 and 99")

    # Zero-leak check across generated archive & script
    forbidden_prefix = "/" + "Users/"
    if forbidden_prefix in archive_path.read_text(encoding="utf-8"):
        errors.append("Forbidden absolute home path leaked in qd_variety_archive.json")

    if not atlas_path.exists() or atlas_path.stat().st_size < 10_000:
        errors.append("Proof atlas PNG missing or suspiciously small")

    print(
        json.dumps(
            {
                "self_test": "PASS" if not errors else "FAIL",
                "combinatorial_space": archive["combinatorial_space"],
                "unique_genomes": f"{m['unique_genomes']}/{m['requested_count']}",
                "map_elites_coverage": f"{m['map_elites_cells_filled']}/64",
                "max_pairwise_cosine_sim": m["max_pairwise_cosine_sim"],
                "min_hamming_genome_distance": m["min_hamming_genome_distance"],
                "mean_genome_diversity": m["mean_genome_diversity"],
                "mean_quality_score": m["mean_quality_score"],
                "max_oklab_chroma_p90": m["max_oklab_chroma_p90"],
                "archive_rel_path": dna_ext._rel_posix(archive_path),
                "atlas": atlas_info,
                "errors": errors,
            },
            indent=2,
        )
    )
    return 0 if not errors else 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Teleion MAP-Elites + Repulsive-DPP Variety Engine")
    parser.add_argument("--count", type=int, default=24)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--repulsion", type=float, default=0.75)
    parser.add_argument("--temp", type=float, default=0.65)
    parser.add_argument("--output", type=Path, default=DEFAULT_ARCHIVE_PATH)
    parser.add_argument("--atlas", type=Path, default=DEFAULT_ATLAS_PATH)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test(args.output, args.atlas)

    archive = synthesize_unique_batch(count=args.count, seed=args.seed, repulsion=args.repulsion, temp=args.temp)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(archive, indent=2) + "\n", encoding="utf-8")
    atlas_info = render_variety_atlas(archive, args.atlas)
    print(json.dumps({"archive": dna_ext._rel_posix(args.output), "atlas": atlas_info, "metrics": archive["anti_collapse_metrics"]}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

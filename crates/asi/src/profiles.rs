// Method and global indices correspond to native/client.h.
#[derive(Clone, Copy)]
pub struct Profile {
    pub id: &'static str,
    #[allow(dead_code)] // Only build fixtures are pinned.
    pub sha256: &'static str,
    pub methods: [usize; 20],
    #[allow(dead_code)] // Resolved from executable sections at runtime.
    pub rpc: usize,
    pub net: (usize, usize),
    pub globals: [usize; 4],
}
pub static PROFILES: [Profile; 4] = [
    Profile {
        id: "R1",
        rpc: 0,
        net: (0x21a0f8, 32),
        sha256: "7e30f3c9cd99d5e2932410f486e8139affa2dad19bd65ad9c328f6a4071943f7",
        methods: [
            0x638a0, 0x64230, 0x66aa0, 0x1340, 0x63310, 0x6b240, 0x66e00, 0x65d30, 0x81030,
            0x6c040, 0x65a50, 0x9bd30, 0x65a70, 0x65ad0, 0x657e0, 0x978d0, 0x80e50, 0x80410,
            0x64450, 0x645a0,
        ],
        globals: [0x21a0e4, 0x21a0e8, 0x21a0b8, 0x21a10c],
    },
    Profile {
        id: "R3",
        rpc: 0,
        net: (0x26e8dc, 48),
        sha256: "9c9b2cc31a4ced6967420b1880c096b5c4e7630e227aa379be4019c21b6fddc1",
        methods: [
            0x66cf0, 0x67680, 0x6aa10, 0x1340, 0x66760, 0x6f140, 0x6ad70, 0x69260, 0x84f40,
            0x6ff40, 0x68f80, 0x9ffe0, 0x68fa0, 0x69000, 0x68d10, 0x9b810, 0x84d60, 0x84320,
            0x678a0, 0x679f0,
        ],
        globals: [0x26e8c8, 0x26e8cc, 0x26e898, 0x26e8f4],
    },
    Profile {
        id: "R5",
        rpc: 0,
        net: (0x26eb94, 48),
        sha256: "b72b5dbe725f81864ca3f78bc7063bda56cc05fc7188af822fa7a754432553a2",
        methods: [
            0x67470, 0x67e00, 0x6b180, 0x1350, 0x66ed0, 0x6f890, 0x6b4e0, 0x699d0, 0x85650,
            0x70630, 0x696f0, 0xa06f0, 0x69710, 0x69770, 0x69480, 0x9bf20, 0x85470, 0x84a30,
            0x68020, 0x68170,
        ],
        globals: [0x26eb80, 0x26eb84, 0x26eb50, 0x26ebac],
    },
    Profile {
        id: "DL",
        rpc: 0,
        net: (0x2aca24, 48),
        sha256: "bccdb297464bd382625635be25585df07a8fa6668bc0015650708e3eb4ffcd4b",
        methods: [
            0x66ee0, 0x67870, 0x6abc0, 0x1350, 0x66950, 0x6f2d0, 0x6af20, 0x69410, 0x850d0,
            0x700d0, 0x69130, 0xa0530, 0x69150, 0x691b0, 0x68ec0, 0x9b9a0, 0x84ef0, 0x844b0,
            0x67a90, 0x67be0,
        ],
        globals: [0x2aca10, 0x2aca14, 0x2ac9e0, 0x2aca3c],
    },
];

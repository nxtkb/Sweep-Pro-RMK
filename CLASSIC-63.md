# Sweep Pro Classic v0.0.63

Source snapshot based on ../p (v0.0.61). Build with the same power.sh environment and sh tools/test-classic.sh, then python3 deliver.py 63. Do not package U3B from this snapshot.

The Classic build used the full feature list to identify flash. R53 and R54 have the same StorageKey, StorageValue and rmk-types definitions and framing dimensions as v61. Feature flags unrelated to their serialization changed the identifier. The board therefore preserved flash but could neither read the previous settings nor store a mate. USB SET success alone does not indicate persistence.

The allowlist in vendor/rmk/src/storage/classic.rs is role-specific and conditional on the known destination schema. Preserve the old header for these same-format records. Unknown headers remain protected. To test, compile tools/classic-storage.rs and vendor/rmk/src/split/pair.rs with rustc --edition 2024 --test separately. The read_schema helper reads only feature 3 (NXS1) for Classic 62+ after checking the device report. The diagnostic reports the stored format, expected format and write availability. Do not interpret an empty in-memory host list on a protected device as erased flash.

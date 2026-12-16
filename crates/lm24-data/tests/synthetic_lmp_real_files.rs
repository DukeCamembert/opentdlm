//! Round trip of a SYNTHETIC `.lmp` (no real one exists in the installation: the game's 24-hour
//! save never starts).
//!
//! The file is built here from the known layout (`0x1B8` + 18 session fields = 57 B + N×4 + N×(154
//! + 4×20) + 2×0x30), written to `%TEMP%`, read back and deleted. It proves that the format closes
//! and that each car gets the fields of its own block.

use std::io::Write;

use lm24_data::saves_and_replays::{
    LMP_CAR_FIELDS, LMP_CAR_BLOCK_SIZE, LMP_HEADER_SIZE, LMP_PLAYER_EXTRA_SIZE,
    LMP_SESSION_FIELDS, LMP_WHEEL_DWORDS, Snapshot,
};

const N_CARS: usize = 2;

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn field_sum() -> usize {
    LMP_CAR_FIELDS.iter().map(|f| f.size).sum()
}

fn build() -> (Vec<u8>, Vec<Vec<Vec<u8>>>) {
    let mut out = vec![0u8; LMP_HEADER_SIZE];
    out[0x004..0x008].copy_from_slice(&5u32.to_le_bytes());
    out[0x008..0x00C].copy_from_slice(&8u32.to_le_bytes());
    out[0x00C..0x010].copy_from_slice(&(N_CARS as u32).to_le_bytes());
    for i in 0..N_CARS {
        out[0x010 + i * 4..0x014 + i * 4].copy_from_slice(&(0x100u32 + i as u32).to_le_bytes());
        out[0x0D0 + i * 4..0x0D4 + i * 4].copy_from_slice(&(0x200u32 + i as u32).to_le_bytes());
    }
    out[0x190..0x194].copy_from_slice(&0x100u32.to_le_bytes());
    out[0x194..0x198].copy_from_slice(&1u32.to_le_bytes());
    out[0x198..0x19C].copy_from_slice(&50_400u32.to_le_bytes());
    out[0x1B4..0x1B8].copy_from_slice(&1u32.to_le_bytes());

    for (i, f) in LMP_SESSION_FIELDS.iter().enumerate() {
        out.extend_from_slice(&vec![0xA0u8.wrapping_add(i as u8); f.size]);
    }
    for i in 0..N_CARS {
        out.extend_from_slice(&(i as u32).to_le_bytes());
    }

    let mut expected = Vec::with_capacity(N_CARS);
    for c in 0..N_CARS {
        let mut fields = Vec::new();
        for (i, f) in LMP_CAR_FIELDS.iter().enumerate() {
            let byte = 0x10u8
                .wrapping_add(i as u8)
                .wrapping_add((c as u8) * 0x20);
            let v = vec![byte; f.size];
            out.extend_from_slice(&v);
            fields.push(v);
        }
        for wheel in 0..4usize {
            for d in 0..LMP_WHEEL_DWORDS {
                let byte = 0x80u8
                    .wrapping_add((wheel * LMP_WHEEL_DWORDS + d) as u8)
                    .wrapping_add((c as u8) * 0x10);
                let v = vec![byte; 4];
                out.extend_from_slice(&v);
                fields.push(v);
            }
        }
        expected.push(fields);
    }
    for i in 0..(2 * LMP_PLAYER_EXTRA_SIZE) {
        out.push(0xE0u8.wrapping_add(i as u8));
    }
    (out, expected)
}

fn read_with_measured_layout(data: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u32>, Vec<Vec<Vec<u8>>>, Vec<u8>) {
    let mut p = 0usize;
    let header = data[p..p + LMP_HEADER_SIZE].to_vec();
    p += LMP_HEADER_SIZE;
    let n_session: usize = LMP_SESSION_FIELDS.iter().map(|f| f.size).sum();
    let session = data[p..p + n_session].to_vec();
    p += n_session;
    let mut indices = Vec::new();
    for _ in 0..N_CARS {
        indices.push(u32le(data, p));
        p += 4;
    }
    let mut cars = Vec::new();
    for _ in 0..N_CARS {
        let mut fields = Vec::new();
        for f in LMP_CAR_FIELDS {
            fields.push(data[p..p + f.size].to_vec());
            p += f.size;
        }
        for _ in 0..4 {
            for _ in 0..LMP_WHEEL_DWORDS {
                fields.push(data[p..p + 4].to_vec());
                p += 4;
            }
        }
        cars.push(fields);
    }
    (
        header,
        session,
        indices,
        cars,
        data[p.min(data.len())..].to_vec(),
    )
}

fn save_in_temp(bytes: &[u8]) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "lm24-lmp-test-{}-{}.lmp",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut f = std::fs::File::create(&path).expect("%TEMP% should accept the file");
    f.write_all(bytes).expect("write");
    path
}

#[test]
fn lmp_format_closes_ida_and_lap() {
    assert_eq!(
        field_sum(),
        154,
        "the 31 fields per car add up to 154 B (the 4 wheels add 80 → 0xEA)"
    );
    assert_eq!(LMP_CAR_BLOCK_SIZE, 234);
    let (bytes, expected) = build();
    let n_session: usize = LMP_SESSION_FIELDS.iter().map(|f| f.size).sum();
    assert_eq!(n_session, 57);
    assert_eq!(
        bytes.len(),
        LMP_HEADER_SIZE + n_session + 4 * N_CARS + N_CARS * 234 + 2 * LMP_PLAYER_EXTRA_SIZE
    );

    let (header, session, indices, cars, rest) = read_with_measured_layout(&bytes);
    assert_eq!(&header, &bytes[..LMP_HEADER_SIZE]);
    assert_eq!(session.len(), 57);
    assert_eq!(indices, vec![0, 1]);
    assert_eq!(rest.len(), 96, "the 2 player blocks of 0x30");
    for (c, fields) in cars.iter().enumerate() {
        assert_eq!(fields.len(), LMP_CAR_FIELDS.len() + 20);
        for (i, (read, written)) in fields.iter().zip(expected[c].iter()).enumerate() {
            assert_eq!(read, written, "car {c} field {i} did not close");
        }
    }
    eprintln!(
        "NOTE: the format closes — {N_CARS} cars × {} fields and the player's 96 B.",
        LMP_CAR_FIELDS.len() + 20
    );
}

#[test]
fn project_reader_hits_in_header_and_in_state() {
    let (bytes, expected) = build();
    let path = save_in_temp(&bytes);
    let snap = Snapshot::open(&path).expect("the synthetic file should open");
    let _ = std::fs::remove_file(&path);

    assert_eq!(snap.header().raw(), &bytes[..LMP_HEADER_SIZE]);
    assert_eq!(snap.header().session_type(), 5);
    assert_eq!(snap.header().track(), 8);
    assert_eq!(snap.header().car_count(), N_CARS as u32);
    assert_eq!(snap.car_indices(), &[0, 1]);
    assert_eq!(snap.session_state().len(), 57);
    assert_eq!(snap.cars().len(), N_CARS);
    let car0 = &snap.cars()[0].fields;
    for (i, (read, written)) in car0
        .iter()
        .take(LMP_CAR_FIELDS.len())
        .zip(expected[0].iter())
        .enumerate()
    {
        assert_eq!(read, written, "car 0 field {i}");
    }
}

#[test]
fn reader_reads_wheels_in_right_place() {
    let (bytes, expected) = build();
    let path = save_in_temp(&bytes);
    let snap = Snapshot::open(&path).expect("the synthetic file should open");
    let _ = std::fs::remove_file(&path);

    assert_eq!(snap.cars().len(), N_CARS);
    for (c, car) in snap.cars().iter().enumerate() {
        assert_eq!(
            car.fields.len(),
            LMP_CAR_FIELDS.len() + 4 * LMP_WHEEL_DWORDS,
            "car {c}: 31 fields + the 4 wheels, from its own block"
        );
        let read: Vec<u8> = car
            .fields
            .iter()
            .take(LMP_CAR_FIELDS.len())
            .flatten()
            .copied()
            .collect();
        let written: Vec<u8> = expected[c]
            .iter()
            .take(LMP_CAR_FIELDS.len())
            .flatten()
            .copied()
            .collect();
        assert_eq!(read, written, "car {c}: the 31 fields are those the builder wrote");
    }
    assert_eq!(
        snap.rest().len(),
        2 * LMP_PLAYER_EXTRA_SIZE,
        "the player's 96 B, at the end"
    );
}

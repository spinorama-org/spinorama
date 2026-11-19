//! Batch EQ must select the target from the TOML headphone catalogue.

use std::process::Command;

#[test]
fn batch_in_ear_uses_in_ear_target_from_catalogue() {
    let root = std::env::temp_dir().join(format!("headphone-eq-shard-{}", std::process::id()));
    let datas = root.join("datas");
    let curve = datas.join("headphones/Test IEM/asr");
    let targets = datas.join("headphone_targets");
    std::fs::create_dir_all(&curve).unwrap();
    std::fs::create_dir_all(&targets).unwrap();
    std::fs::write(
        datas.join("headphones.toml"),
        "[headphones.\"Test IEM\"]\nshape = \"in-ear\"\n",
    )
    .unwrap();
    let csv = "frequency,spl\n20,70\n100,70\n500,70\n1000,70\n3000,70\n6000,70\n20000,70\n";
    std::fs::write(curve.join("frequency_response.csv"), csv).unwrap();
    // An over-ear fallback must fail because only the correct target exists.
    std::fs::write(targets.join("harman_inear_2019.csv"), csv).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_generate-peq-headphone"))
        .args([
            "--batch",
            "--only",
            "Test IEM",
            "--maxeval",
            "1",
            "--max-peq",
            "1",
            "--jobs",
            "1",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for file in [
        "iir-autoeq-score.txt",
        "iir-autoeq-flat.txt",
        "autoeq_score.json",
    ] {
        assert!(datas.join("headphone_eq/Test IEM").join(file).is_file());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn batch_reads_stereo_measurement_after_reference_section() {
    let root =
        std::env::temp_dir().join(format!("headphone-eq-multisection-{}", std::process::id()));
    let datas = root.join("datas");
    let curve = datas.join("headphones/Test IEM/asr");
    let targets = datas.join("headphone_targets");
    std::fs::create_dir_all(&curve).unwrap();
    std::fs::create_dir_all(&targets).unwrap();
    std::fs::write(
        datas.join("headphones.toml"),
        "[headphones.\"Test IEM\"]\nshape = \"in-ear\"\n",
    )
    .unwrap();
    let csv = "Frequency, SPL\n20,70\n100,70\n1000,70\n20000,70\nHz,dBSPL,Hz,dBSPL\n20,75,20,76\n100,75,100,76\n500,75,500,76\n1000,75,1000,76\n3000,75,3000,76\n6000,75,6000,76\n20000,75,20000,76\n";
    std::fs::write(curve.join("frequency_response.csv"), csv).unwrap();
    std::fs::write(
        targets.join("harman_inear_2019.csv"),
        "frequency,spl\n20,70\n100,70\n500,70\n1000,70\n3000,70\n6000,70\n20000,70\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_generate-peq-headphone"))
        .args([
            "--batch",
            "--only",
            "Test IEM",
            "--maxeval",
            "1",
            "--max-peq",
            "1",
            "--jobs",
            "1",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        datas
            .join("headphone_eq/Test IEM/autoeq_score.json")
            .is_file()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn batch_finds_catalogue_name_containing_a_slash() {
    let root = std::env::temp_dir().join(format!("headphone-eq-nested-{}", std::process::id()));
    let datas = root.join("datas");
    let curve = datas.join("headphones/Test IEM/Variant/asr");
    let targets = datas.join("headphone_targets");
    std::fs::create_dir_all(&curve).unwrap();
    std::fs::create_dir_all(&targets).unwrap();
    std::fs::write(
        datas.join("headphones.toml"),
        "[headphones.\"Test IEM/Variant\"]\nshape = \"in-ear\"\n",
    )
    .unwrap();
    let csv = "frequency,spl\n20,70\n100,70\n500,70\n1000,70\n3000,70\n6000,70\n20000,70\n";
    std::fs::write(curve.join("frequency_response.csv"), csv).unwrap();
    std::fs::write(targets.join("harman_inear_2019.csv"), csv).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_generate-peq-headphone"))
        .args([
            "--batch",
            "--only",
            "Test IEM/Variant",
            "--maxeval",
            "1",
            "--max-peq",
            "1",
            "--jobs",
            "1",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        datas
            .join("headphone_eq/Test IEM/Variant/autoeq_score.json")
            .is_file()
    );
    std::fs::remove_dir_all(root).unwrap();
}

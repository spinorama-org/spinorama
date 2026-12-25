//! End-to-end smoke test: anonymous measurements, attribution, docs, and cached renders.
//!
//! Spawns the real binary on a loopback port against a minimal
//! fixture tree; no Python involved.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PORT: u16 = 18231;
const HEADPHONE_CSV: &str =
    "Left X,Left Y,Right X,Right Y\n20,83.0123456789,20,82.0123456789\n1000,82.125,1000,82.25\n";

fn fixture() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("spinorama-api-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).expect("assets");
    std::fs::create_dir_all(dir.join("speakers/Test Speaker/ASR/asr")).expect("spin");
    std::fs::write(
        dir.join("assets/metadata.json"),
        r#"{"Test Speaker":{"brand":"Test","model":"Speaker","type":"passive","price":"1","shape":"bookshelves","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","format":"klippel","review":"https://example.com/review","review_published":"20240301"},"other":{"origin":"Other","format":"klippel"},"eac":{"origin":"ErinsAudioCorner","format":"klippel","public_api":false},"eacpub":{"origin":"ErinsAudioCorner","format":"klippel"}}},"Old Speaker":{"brand":"Old","model":"Speaker","type":"passive","price":"1","shape":"bookshelves","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","format":"klippel","review_published":"20230501"}}}}"#,
    )
    .expect("metadata");
    std::fs::write(
        dir.join("speakers/Test Speaker/ASR/asr/CEA2034.json"),
        r#"{"data":[{"name":"On Axis","x":[100.0,1000.0],"y":[80.0,85.0]}]}"#,
    )
    .expect("figure");
    let blocked = dir.join("speakers/Test Speaker/ErinsAudioCorner/eac");
    std::fs::create_dir_all(&blocked).expect("blocked data folder");
    std::fs::copy(
        dir.join("speakers/Test Speaker/ASR/asr/CEA2034.json"),
        blocked.join("CEA2034.json"),
    )
    .expect("restricted figure");
    let eacpub = dir.join("speakers/Test Speaker/ErinsAudioCorner/eacpub");
    std::fs::create_dir_all(&eacpub).expect("public EAC data folder");
    std::fs::copy(
        dir.join("speakers/Test Speaker/ASR/asr/CEA2034.json"),
        eacpub.join("CEA2034.json"),
    )
    .expect("public EAC figure");
    for (version, source) in [("eac_eq", &blocked), ("eacpub_eq", &eacpub)] {
        let equalized = source.with_file_name(version);
        std::fs::create_dir_all(&equalized).expect("EQ data folder");
        std::fs::copy(source.join("CEA2034.json"), equalized.join("CEA2034.json"))
            .expect("EQ figure");
    }
    let eac_traces = blocked.join("traces");
    std::fs::create_dir_all(&eac_traces).expect("restricted traces");
    std::fs::write(eac_traces.join("CEA2034.json"), bundle_json()).expect("restricted bundle");
    // Filter bundles for both ASR (public) and ErinsAudioCorner (restricted) on the mixed speaker.
    for origin in ["ASR", "ErinsAudioCorner"] {
        let filter_traces = dir.join(format!("speakers/Test Speaker/{origin}/filters/traces"));
        std::fs::create_dir_all(&filter_traces).expect("filter traces");
        std::fs::write(filter_traces.join("filters_spin_noeq.json"), bundle_json())
            .expect("filter bundle");
    }

    // Trace bundles for the /compare.webp overlay (one per speaker).
    for speaker in ["Test Speaker", "Old Speaker"] {
        let traces = dir.join(format!("speakers/{speaker}/ASR/asr/traces"));
        std::fs::create_dir_all(&traces).expect("traces");
        let mut bundle: serde_json::Value = serde_json::from_str(&bundle_json()).unwrap();
        if speaker == "Old Speaker" {
            bundle["freq_min"] = 50.0.into();
            bundle["freq_max"] = 10000.0.into();
            bundle["y_range"] = serde_json::json!([-35, 10]);
            bundle["traces"].as_array_mut().unwrap().extend([
                serde_json::json!({"name":"Listening Window", "y_values":[-20,-9,-3,0]}),
                serde_json::json!({"name":"Early Reflections", "y_values":[-32,-19,-13,-10]}),
                serde_json::json!({"name":"Sound Power DI", "axis":"y2", "y_values":[0, 2, 7, 20]}),
            ]);
        }
        std::fs::write(traces.join("CEA2034.json"), bundle.to_string()).expect("bundle");
    }
    std::fs::write(
        dir.join("assets/headphone_metadata.json"),
        r#"{"Test Headphone":{"brand":"Test","model":"Headphone","shape":"in-ear","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"},"eac":{"origin":"ErinsAudioCorner","public_api":false}}}}"#,
    ).expect("headphone metadata");
    let headphone_csv = dir.join("assets/headphones/Test Headphone/asr");
    std::fs::create_dir_all(&headphone_csv).expect("headphone data folder");
    std::fs::write(headphone_csv.join("frequency_response.csv"), HEADPHONE_CSV)
        .expect("headphone frequency response");
    for (origin, version, graph) in [
        ("ASR", "asr", "Frequency Response Compensated"),
        ("ASR", "asr_eq_autoeq_score", "Target Deviation"),
        ("ErinsAudioCorner", "eac", "Frequency Response Compensated"),
    ] {
        let traces = dir.join(format!(
            "headphones-graphs/Test Headphone/{origin}/{version}/traces"
        ));
        std::fs::create_dir_all(&traces).expect("headphone traces");
        let curve = if version == "asr" {
            2.01234567890123
        } else {
            3.0
        };
        let mut bundle = serde_json::json!({
            "freq_min": 20.0, "freq_max": 20000.0, "points": 4, "y_range": [-45, 5],
            "traces": [
                {"name": "Measurement", "y_values": [curve, null, curve, curve]},
                {"name": "Harman Target (in-ear)", "dash": "dash", "y_values": [0.0, 1.0, 2.0, 3.0]},
                {"name": "Zero", "showlegend": false, "y_values": [0.0, 0.0, 0.0, 0.0]},
            ]
        });
        if version == "asr" {
            bundle["v"] = 3.into();
            bundle.as_object_mut().unwrap().remove("points");
            for trace in bundle["traces"].as_array_mut().unwrap() {
                trace["x_values"] = serde_json::json!([20.0, 71.0123456789, 3091.0, 20000.0]);
            }
        }
        std::fs::write(traces.join(format!("{graph}.json")), bundle.to_string())
            .expect("headphone bundle");
    }
    dir
}

/// Minimal bundle JSON: one 4-point trace, int16-encoded (see compare.rs).
fn bundle_json() -> String {
    fn b64(bytes: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().fold(0u32, |acc, b| (acc << 8) | u32::from(*b))
                << (8 * (3 - chunk.len()));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }
    let values: Vec<u8> = [0i16, -100, -200, -300]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    format!(
        r##"{{"freq_min":20.0,"freq_max":20000.0,"points":4,"y_range":[-45,5],"traces":[{{"name":"On Axis","axis":"y","color":"#ff0000","y_int16_b64":"{}"}}]}}"##,
        b64(&values)
    )
}

fn request_raw(path: &str) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", PORT)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
        .expect("write");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("header end");
    let headers = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status: u16 = headers
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, headers, raw[split + 4..].to_vec())
}

fn samples(array: &serde_json::Value) -> Vec<f64> {
    use base64::Engine;
    assert_eq!(array["dtype"], "f8");
    base64::engine::general_purpose::STANDARD
        .decode(array["bdata"].as_str().unwrap())
        .unwrap()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|sample| f64::from_le_bytes(*sample))
        .collect()
}

fn request(path: &str) -> (u16, String) {
    let (status, _, body) = request_raw(path);
    (status, String::from_utf8(body).expect("UTF-8 response"))
}

const APP_TOKEN: &str = "spinorama-test-token";

fn request_app(path: &str, token: Option<&str>) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", PORT)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n{auth}\r\n").as_bytes())
        .expect("write");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("header end");
    let headers = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status: u16 = headers
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, headers, raw[split + 4..].to_vec())
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn api_smoke() {
    let dir = fixture();
    let child = Command::new(env!("CARGO_BIN_EXE_spinorama-api"))
        .arg("serve")
        .env("SPINORAMA_API_FILES", &dir)
        .env("SPINORAMA_API_BIND", format!("tcp:127.0.0.1:{PORT}"))
        .env("SPINORAMA_COMPARE_CACHE", dir.join("compare-cache"))
        .env(
            "SPINORAMA_APP_TOKEN_SHA256",
            "f9a44187af3099b20cae9e30fc76306cc9bf28aa6655d7d232c739d2513bcede",
        )
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            std::fs::File::create(dir.join("events.jsonl")).expect("event log"),
        ))
        .spawn()
        .expect("spawn server");
    let _server = Server(child);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect(("127.0.0.1", PORT)).is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "server did not start");
        std::thread::sleep(Duration::from_millis(50));
    }

    assert_eq!(request("/docs").0, 200);
    assert_eq!(request("/openapi.json").0, 200);

    let (status, body) = request("/v1/brands");
    assert_eq!(status, 200);
    assert!(body.contains("\"Test\""), "brands: {body}");

    let (status, body) = request("/v1/speaker/Test%20Speaker/metadata");
    assert_eq!(status, 200);
    assert!(body.contains("\"asr\""), "metadata: {body}");
    assert!(
        !body.contains("\"eac\":"),
        "public_api=false must be filtered: {body}"
    );
    assert!(
        body.contains("\"eacpub\""),
        "EAC origin alone must stay public: {body}"
    );
    let metadata: serde_json::Value = serde_json::from_str(&body).unwrap();
    let (status, bulk) = request("/v1/catalog/speakers");
    assert_eq!(status, 200);
    let catalog: serde_json::Value = serde_json::from_str(&bulk).unwrap();
    assert_eq!(catalog["Test Speaker"], metadata);
    assert_eq!(metadata["measurements"]["asr"]["created_at"], "2024-03-01");
    assert_eq!(metadata["measurements"]["asr"]["updated_at"], "2024-03-01");
    assert_eq!(
        metadata["measurements"]["asr"]["source_url"],
        "https://example.com/review"
    );
    assert!(metadata["measurements"]["other"].get("license").is_some());
    assert!(
        metadata["measurements"]["other"]
            .get("created_at")
            .is_none()
    );

    let (status, body) = request("/v1/speaker/Test%20Speaker/version/asr/measurements/CEA2034");
    assert_eq!(status, 200);
    let figure: serde_json::Value = serde_json::from_str(&body).expect("speaker figure");
    assert_eq!(figure["measurement"], "CEA2034");
    assert_eq!(
        figure["metadata"]["source_url"],
        metadata["measurements"]["asr"]["source_url"]
    );
    assert_eq!(figure["metadata"]["format"], "klippel");
    assert!(
        figure["metadata"]["data_version"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(figure["data"][0]["y"], serde_json::json!([80.0, 85.0]));

    for version in ["eacpub", "eacpub_eq"] {
        let path = format!("/v1/speaker/Test%20Speaker/version/{version}/measurements/CEA2034");
        let (status, body) = request(&path);
        let public: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(status, 200);
        assert_eq!(public["metadata"]["origin"], "ErinsAudioCorner");
        assert_eq!(public["data"][0]["y"], serde_json::json!([80.0, 85.0]));
    }

    let frequency_response = "/v1/headphone/Test%20Headphone/frequency_response";
    assert_eq!(
        request(&format!("{frequency_response}?format=csv")),
        (200, HEADPHONE_CSV.to_owned())
    );
    let (status, body) = request(frequency_response);
    assert_eq!(status, 200);
    let csv: serde_json::Value = serde_json::from_str(&body).expect("CSV envelope");
    assert_eq!(csv["measurement"], "Frequency Response");
    assert_eq!(csv["metadata"]["origin"], "ASR");
    assert_eq!(csv["format"], "csv");
    assert_eq!(csv["data"], HEADPHONE_CSV);

    let headphone = "/v1/headphone/Test%20Headphone/version/asr/measurements";
    let reference = format!("{headphone}/Frequency%20Response%20Compensated");
    let eq = format!("{headphone}/Target%20Deviation?eq=autoeq_score");
    assert_eq!(
        request(&format!("{headphone}/Target%20Deviation?eq=autoeq_flat")).0,
        404
    );
    assert_eq!(request(&reference.replace("/asr/", "/eac/")).0, 404);
    for (route, measurement, expected) in [
        (
            reference,
            "Frequency Response Compensated",
            2.01234567890123,
        ),
        (eq, "Target Deviation", 3.0),
    ] {
        let (status, body) = request(&route);
        assert_eq!(status, 200, "{body}");
        let plot: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(plot["measurement"], measurement);
        assert_eq!(plot["metadata"]["origin"], "ASR");
        assert_eq!(
            plot["metadata"]["license"],
            "https://creativecommons.org/licenses/by-nc-sa/4.0/"
        );
        assert_eq!(plot["layout"]["xaxis"]["type"], "log");
        let measured = samples(&plot["data"][0]["y"]);
        assert_eq!([measured[0], measured[2], measured[3]], [expected; 3]);
        if measurement == "Frequency Response Compensated" {
            assert_eq!(
                samples(&plot["data"][0]["x"]),
                [20.0, 71.0123456789, 3091.0, 20000.0]
            );
        }
        assert!(measured[1].is_nan());
        assert_eq!(samples(&plot["data"][1]["y"]), [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(samples(&plot["data"][2]["y"]), [0.0; 4]);
    }

    let (status, headers, _) =
        request_raw("/v1/speaker/Test%20Speaker/version/asr/measurements/CEA2034");
    assert_eq!(status, 200);
    assert_eq!(headers.matches("Cache-Control:").count(), 1);
    assert!(headers.contains("Cache-Control: public, max-age=300"));
    assert!(headers.contains("Access-Control-Allow-Origin: *"));
    assert!(headers.contains("Link: <https://creativecommons.org/licenses/by-nc-sa/4.0/>"));
    assert_eq!(request("/v1/pack/key").0, 404);
    assert_eq!(request("/demo/v1/speakers").0, 404);

    for version in ["eac", "eac_eq"] {
        let path = format!("/v1/speaker/Test%20Speaker/version/{version}/measurements/CEA2034");
        let (_, headers, body) = request_raw(&path);
        assert!(headers.contains("Cache-Control: no-store"));
        let denied: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(denied.get("data").is_none());
        assert!(denied.get("error").is_some());
        let (status, headers, body) =
            request_app(&path.replacen("/v1/", "/v1/app/", 1), Some(APP_TOKEN));
        let unlocked: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, 200);
        assert!(headers.contains("Cache-Control: private, no-store"));
        assert_eq!(unlocked["data"][0]["y"], serde_json::json!([80.0, 85.0]));
    }

    // Native-app routes: restricted measurements behind the bearer token.
    let app_meta = "/v1/app/speaker/Test%20Speaker/metadata";
    assert_eq!(request_app(app_meta, None).0, 401);
    assert_eq!(request_app(app_meta, Some("wrong-token")).0, 401);
    let (status, headers, body) = request_app(app_meta, Some(APP_TOKEN));
    assert_eq!(status, 200);
    let app_metadata: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        app_metadata["measurements"]["eac"]["public_api"],
        serde_json::json!(false)
    );
    assert!(
        headers.contains("Cache-Control: private, no-store"),
        "{headers}"
    );
    assert!(
        !headers.contains("Access-Control-Allow-Origin:"),
        "authenticated app routes must not emit wildcard CORS: {headers}"
    );
    // The app catalogue carries restricted measurements; the public
    // one asserted above does not.
    let (status, _, body) = request_app("/v1/app/catalog/speakers", Some(APP_TOKEN));
    assert_eq!(status, 200);
    let app_catalog: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        app_catalog["Test Speaker"]["measurements"]["eac"]["public_api"],
        serde_json::json!(false)
    );
    assert_eq!(request_app("/v1/app/catalog/speakers", None).0, 401);

    // Restricted pictures: anonymous requests (colour or not) get
    // nothing; the bearer token unlocks the normal colour render.
    let graph = "/graph-render/graph.webp?measurement=CEA2034&w=900&speaker=Test%20Speaker";
    for colorful in ["1", "0"] {
        let path = format!("{graph}&origin=ErinsAudioCorner&version=eac&colorful={colorful}");
        let (status, headers, body) = request_raw(&path);
        assert_eq!(status, 404, "restricted graph must not render: {headers}");
        assert!(headers.contains("Cache-Control: no-store"), "{headers}");
        assert_ne!(&body[..4], b"RIFF", "restricted graph must not render");
    }
    let restricted_path = format!("{graph}&origin=ErinsAudioCorner&version=eac&colorful=1");
    assert_eq!(request_app(&restricted_path, Some("wrong-token")).0, 404);
    let (status, headers, unlocked_color) = request_app(&restricted_path, Some(APP_TOKEN));
    assert_eq!(status, 200);
    assert!(
        headers.contains("Cache-Control: private, no-store"),
        "{headers}"
    );
    assert!(
        !headers.contains("Access-Control-Allow-Origin:"),
        "restricted render must not emit wildcard CORS: {headers}"
    );
    assert_eq!(&unlocked_color[..4], b"RIFF");
    // Filter graphs on a mixed speaker with a public default must check the requested origin:
    // restricted ErinsAudioCorner filters stay blocked anonymously while ASR filters work.
    let eac_filters = "/graph-render/graph.webp?measurement=filters_spin_noeq&w=900\
        &speaker=Test%20Speaker&origin=ErinsAudioCorner&version=filters";
    let (status, headers, body) = request_raw(eac_filters);
    assert_eq!(
        status, 404,
        "restricted origin filters must not render: {headers}"
    );
    assert_ne!(body.get(..4), Some(b"RIFF".as_slice()));
    let (status, headers, body) = request_app(eac_filters, Some(APP_TOKEN));
    assert_eq!(
        status, 200,
        "authorized origin filters must render: {headers}"
    );
    assert!(
        headers.contains("Cache-Control: private, no-store"),
        "{headers}"
    );
    assert!(
        !headers.contains("Access-Control-Allow-Origin:"),
        "{headers}"
    );
    assert_eq!(&body[..4], b"RIFF");
    let asr_filters = "/graph-render/graph.webp?measurement=filters_spin_noeq&w=900\
        &speaker=Test%20Speaker&origin=ASR&version=filters";
    let (status, headers, body) = request_raw(asr_filters);
    assert_eq!(status, 200, "public origin filters must render: {headers}");
    assert_eq!(&body[..4], b"RIFF");
    // Mismatched origin or unknown version must fail closed rather than falling back to default.
    assert_eq!(
        request_raw(&format!("{graph}&origin=ErinsAudioCorner&version=asr")).0,
        404
    );
    assert_eq!(
        request_raw(&format!("{graph}&origin=ErinsAudioCorner&version=unknown")).0,
        404
    );
    let (_, _, unlocked_mono) = request_app(
        &format!("{graph}&origin=ErinsAudioCorner&version=eac&colorful=0"),
        Some(APP_TOKEN),
    );
    assert_ne!(
        unlocked_color, unlocked_mono,
        "authorized restricted graph must honour colorful"
    );
    let (_, _, public_color) = request_raw(&format!("{graph}&origin=ASR&version=asr&colorful=1"));
    let (_, _, public_mono) = request_raw(&format!("{graph}&origin=ASR&version=asr&colorful=0"));
    assert_ne!(
        public_color, public_mono,
        "public graph must honour colorful"
    );

    // Compare picture: public, rendered once then served from cache.
    let compare_path = "/compare.webp?measurement=CEA2034&w=900\
        &a_speaker=Test%20Speaker&a_origin=ASR&a_version=asr\
        &b_speaker=Old%20Speaker&b_origin=ASR&b_version=asr";
    let (status, headers, body) = request_raw(compare_path);
    assert_eq!(status, 200, "compare: {headers}");
    assert!(
        headers.contains("X-Compare-Cache: miss"),
        "headers: {headers}"
    );
    assert_eq!(&body[..4], b"RIFF");
    assert_eq!(&body[8..12], b"WEBP");
    let (status, headers, again) = request_raw(compare_path);
    assert_eq!(status, 200);
    assert!(
        headers.contains("X-Compare-Cache: hit"),
        "headers: {headers}"
    );
    assert_eq!(body, again, "cached bytes must be identical");
    let pair_path =
        compare_path.replace("/compare.webp", "/compare-render/paired-v1.zip") + "&dark=1";
    let (status, headers, body) = request_raw(&pair_path);
    assert_eq!(status, 200, "paired images: {headers}");
    assert!(
        headers.contains("Content-Type: application/zip"),
        "{headers}"
    );
    assert!(headers.contains("X-Compare-Cache: miss"), "{headers}");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&body)).expect("paired archive");
    assert_eq!(archive.len(), 2);
    let [a, b] = ["a.webp", "b.webp"].map(|name| {
        let mut bytes = Vec::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
            .unwrap()
            .to_rgb8()
    });
    assert_eq!(
        a.dimensions(),
        b.dimensions(),
        "both plots fit the same frame"
    );
    assert_ne!(a, b, "each panel contains a different measurement");
    assert!(
        [&a, &b]
            .iter()
            .all(|panel| panel.get_pixel(20, 20).0.iter().all(|&value| value < 35))
    );
    let (status, headers, cached) = request_raw(&pair_path);
    assert_eq!(status, 200);
    assert!(headers.contains("X-Compare-Cache: hit"), "{headers}");
    assert_eq!(body, cached);
    let (status, _, _) = request_raw(&pair_path.replace("Old%20Speaker", "Missing"));
    assert_eq!(status, 404);
    let (status, _, _) = request_raw(
        "/compare.webp?measurement=SPL%20Horizontal%20Globe&w=900\
         &a_speaker=Test%20Speaker&a_origin=ASR&a_version=asr\
         &b_speaker=Old%20Speaker&b_origin=ASR&b_version=asr",
    );
    assert_eq!(status, 400, "non-whitelisted measurement rejected");

    // A comparison touching a restricted measurement is token-only.
    let restricted_compare = "/compare.webp?measurement=CEA2034&w=900\
        &a_speaker=Test%20Speaker&a_origin=ASR&a_version=asr\
        &b_speaker=Test%20Speaker&b_origin=ErinsAudioCorner&b_version=eac";
    assert_eq!(request_raw(restricted_compare).0, 404);
    let (status, headers, body) = request_app(restricted_compare, Some(APP_TOKEN));
    assert_eq!(status, 200, "authorized compare: {headers}");
    assert!(
        headers.contains("Cache-Control: private, no-store"),
        "{headers}"
    );
    assert_eq!(&body[..4], b"RIFF");

    // WASM session PoW bootstrap (/v1/session) and canary scraper trap (429).
    let (status, ch_headers, ch_body) = request_raw("/v1/session");
    assert_eq!(status, 200, "session challenge: {ch_headers}");
    assert!(ch_headers.contains("Cache-Control: private, no-store"));
    let ch_json: serde_json::Value = serde_json::from_slice(&ch_body).expect("challenge JSON");
    let challenge = ch_json["challenge"].as_str().expect("challenge token");
    let difficulty = u8::try_from(ch_json["difficulty"].as_u64().unwrap_or(0)).unwrap_or(0);
    let caps: u8 = 5; // CAP_HARDWARE_WEBGPU | CAP_COOP_SAB
    let mut counter: u64 = 0;
    loop {
        use sha2::{Digest as _, Sha256};
        let digest = Sha256::digest(format!("{challenge}:{counter}:{caps}").as_bytes());
        let mut zeros = 0u32;
        for &b in &digest {
            if b == 0 {
                zeros += 8;
            } else {
                zeros += b.leading_zeros();
                break;
            }
        }
        if zeros >= u32::from(difficulty) {
            break;
        }
        counter += 1;
    }
    let post_body = serde_json::json!({
        "challenge": challenge,
        "counter": counter,
        "capabilities": caps,
    })
    .to_string();
    {
        let mut stream = TcpStream::connect(("127.0.0.1", PORT)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        stream
            .write_all(
                format!(
                    "POST /v1/session HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    post_body.len(),
                    post_body
                )
                .as_bytes(),
            )
            .expect("write session POST");
        let mut raw = String::new();
        stream.read_to_string(&mut raw).expect("read session POST");
        assert!(raw.starts_with("HTTP/1.1 200 OK"), "session POST: {raw}");
        assert!(
            raw.contains("Set-Cookie: spin_sid="),
            "missing Set-Cookie: {raw}"
        );
    }
    // Hit canary speaker from an isolated X-Real-IP so loopback tests stay unaffected.
    {
        let mut stream = TcpStream::connect(("127.0.0.1", PORT)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        stream
            .write_all(
                b"GET /v1/speaker/Spinorama%20Calibration%20Canary/version/asr/measurements/CEA2034 HTTP/1.1\r\n\
                  Host: measurements.spinorama.org\r\n\
                  X-Real-IP: 203.0.113.200\r\n\
                  User-Agent: Mozilla/5.0 Chrome/131.0.0.0\r\n\r\n",
            )
            .expect("write canary GET");
        let mut raw = String::new();
        stream.read_to_string(&mut raw).expect("read canary GET");
        assert!(
            raw.starts_with("HTTP/1.1 429 Too Many Requests"),
            "canary must trigger 429: {raw}"
        );
        assert!(raw.contains("Retry-After:"), "missing Retry-After: {raw}");
    }

    // Reject oversized and ambiguous framing before allocating or routing a body.
    for headers in [
        format!("X-Oversized: {}\r\n", "a".repeat(33 * 1024)),
        "Content-Length: 1048577\r\n".to_owned(),
        "Content-Length: 0\r\nContent-Length: 1\r\n".to_owned(),
        "Transfer-Encoding: chunked\r\n".to_owned(),
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", PORT)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(6)))
            .expect("timeout");
        let _ = stream.write_all(format!("POST /v1/validate HTTP/1.1\r\n{headers}\r\n").as_bytes());
        let mut raw = String::new();
        let _ = stream.read_to_string(&mut raw);
        assert!(raw.starts_with("HTTP/1.1 400"), "rejected framing: {raw}");
    }
    // More incomplete clients than the connection cap must be closed promptly;
    // accepted clients have a total request deadline, including trickled bytes.
    let mut idle = Vec::new();
    for _ in 0..40 {
        let mut stream = TcpStream::connect(("127.0.0.1", PORT)).expect("idle connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .expect("timeout");
        let _ = stream.write_all(b"GET /docs HTTP/1.1\r\nX-Incomplete: ");
        idle.push(stream);
    }
    std::thread::sleep(Duration::from_millis(200));
    let mut closed = 0;
    for stream in &mut idle {
        let mut byte = [0];
        stream.set_nonblocking(true).expect("nonblocking");
        match stream.read(&mut byte) {
            Ok(0) => closed += 1,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => closed += 1,
            _ => {}
        }
    }
    assert!(closed >= 8, "excess connections closed: {closed}");
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(
        request("/docs").0,
        200,
        "idle permits released by deadlines"
    );
    let log = std::fs::read_to_string(dir.join("events.jsonl")).expect("events");
    let events: Vec<serde_json::Value> = log
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert!(events.iter().any(|event| event["request_id"].is_string()
        && event["duration_ms"].is_number()
        && event["timestamp_unix_ms"].is_number()));
    assert!(events.iter().all(|event| {
        event["timestamp_utc"]
            .as_str()
            .is_some_and(|timestamp| chrono::DateTime::parse_from_rfc3339(timestamp).is_ok())
    }));
    assert!(events.iter().any(|e| e["render_outcome"] == "hit"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn startup_errors_include_a_readable_utc_timestamp() {
    let root = std::env::temp_dir().join(format!("spinorama-missing-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let output = Command::new(env!("CARGO_BIN_EXE_spinorama-api"))
        .arg("serve")
        .env("SPINORAMA_API_FILES", &root)
        .output()
        .expect("run API");
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    let timestamp = error.split_whitespace().next().expect("timestamp");
    assert!(
        chrono::DateTime::parse_from_rfc3339(timestamp).is_ok(),
        "{error}"
    );
    assert!(error.contains("spinorama-api: Cannot find"), "{error}");
}

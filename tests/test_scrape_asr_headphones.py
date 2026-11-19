"""Verify discovery of new and partially downloaded headphone reviews."""

from unittest.mock import patch

import requests
import pytest

from scripts import scrape_asr_headphones as scraper
from scripts import generate_headphone_datas as catalogue


ENTRY = {
    "Brand": "Aune Audio",
    "Model": "AR9000",
    "DeviceType": "Over-Ear",
    "ReviewLink": "https://example.test/review",
    "ReviewDate": "2026-11-15",
}


def test_existing_directory_without_measurement_is_scraped(tmp_path, monkeypatch):
    monkeypatch.setattr(scraper, "HEADPHONES_ROOT", str(tmp_path))
    monkeypatch.setattr(scraper, "fetch_headphone_index", lambda: [ENTRY])
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    monkeypatch.setattr(
        scraper, "_find_attachments", lambda _: [("response.csv", "https://example.test/data")]
    )
    monkeypatch.setattr(scraper, "_download_best_fr", lambda _: "frequency,spl\n100,80\n")
    (tmp_path / "Aune Audio AR9000").mkdir()
    results = scraper.scrape_asr_headphones(headphone="Aune Audio AR9000")
    assert results[0]["csv_downloaded"]
    assert (
        tmp_path / "Aune Audio AR9000/asr/frequency_response.csv"
    ).read_text() == "frequency,spl\n100,80\n"


def test_failed_rescrape_keeps_original_file(tmp_path, monkeypatch):
    monkeypatch.setattr(scraper, "HEADPHONES_ROOT", str(tmp_path))
    monkeypatch.setattr(scraper, "fetch_headphone_index", lambda: [ENTRY])
    monkeypatch.setattr(scraper, "has_valid_csv", lambda _: False)
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    monkeypatch.setattr(scraper, "_find_attachments", lambda _: [])
    path = tmp_path / "Aune Audio AR9000/asr/frequency_response.csv"
    path.parent.mkdir(parents=True)
    path.write_text("previous data")
    scraper.scrape_asr_headphones(rescrape_bad=True)
    assert path.read_text() == "previous data"


def test_index_failure_is_not_reported_as_empty_success():
    with (
        patch.object(scraper.requests, "get", side_effect=requests.ConnectionError("offline")),
        pytest.raises(RuntimeError, match="Failed to fetch headphone index"),
    ):
        scraper.fetch_headphone_index()


def test_rejects_invalid_empty_index():
    response = requests.Response()
    response.status_code = 200
    response._content = b'{"success": true, "headphoneall": []}'
    with (
        patch.object(scraper.requests, "get", return_value=response),
        pytest.raises(ValueError, match="empty or invalid"),
    ):
        scraper.fetch_headphone_index()


@pytest.mark.parametrize("module", [scraper, catalogue])
def test_partial_index_is_rejected_before_updating_data(module):
    response = requests.Response()
    response.status_code = 200
    response._content = b'{"success": true, "headphoneall": [{"Brand": "Example"}], "totalRecordCount": 2}'
    with (
        patch.object(module.requests, "get", return_value=response),
        pytest.raises(ValueError, match="incomplete: received 1, reported 2"),
    ):
        module.fetch_headphone_index()


def test_wireless_in_ear_has_inear_shape():
    assert scraper.DEVICE_TYPE_MAP["Wireless In-Ear"] == "in-ear"


def test_only_review_post_attachments_are_candidates():
    response = requests.Response()
    response.status_code = 200
    response._content = b"""<article class="message message--post"><a class="file-preview" href="/first">Frequency Response.zip</a></article>
    <article class="message message--post"><a class="file-preview" href="/reply">Unrelated Frequency Response.zip</a></article>"""
    with patch.object(scraper.requests, "get", return_value=response):
        attachments = scraper._find_attachments("https://example.test/review")
    assert attachments == [("Frequency Response.zip", "https://www.audiosciencereview.com/first")]


def test_index_link_to_specific_post_uses_that_post():
    response = requests.Response()
    response.status_code = 200
    response._content = b"""<article class="message message--post" id="js-post-1"><a class="file-preview" href="/first">Other.zip</a></article>
    <article class="message message--post" id="js-post-42"><a class="file-preview" href="/right">Frequency Response.zip</a></article>"""
    with patch.object(scraper.requests, "get", return_value=response):
        attachments = scraper._find_attachments("https://example.test/review#post-42")
    assert attachments == [("Frequency Response.zip", "https://www.audiosciencereview.com/right")]


def test_review_network_failure_does_not_look_like_no_attachments(monkeypatch):
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    with (
        patch.object(scraper.requests, "get", side_effect=requests.ConnectionError("offline")),
        pytest.raises(RuntimeError, match="Failed to fetch headphone review"),
    ):
        scraper._find_attachments("https://example.test/review")


def test_missing_review_post_is_reported():
    response = requests.Response()
    response.status_code = 200
    response._content = b"<html><body>Unexpected response</body></html>"
    with (
        patch.object(scraper.requests, "get", return_value=response),
        pytest.raises(RuntimeError, match="Review post not found"),
    ):
        scraper._find_attachments("https://example.test/review")


def test_failed_attachment_is_not_reported_as_no_measurement(monkeypatch):
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    with (
        patch.object(scraper.requests, "get", side_effect=requests.Timeout("offline")),
        pytest.raises(RuntimeError, match="Failed to download headphone attachments"),
    ):
        scraper._download_best_fr([("response.csv", "https://example.test/data")])


def test_failed_attachment_does_not_prevent_a_later_valid_measurement(monkeypatch):
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    response = requests.Response()
    response.status_code = 200
    response._content = b"measurement"
    monkeypatch.setattr(scraper, "_try_extract_fr", lambda _content, _name: "valid measurement")
    with patch.object(scraper.requests, "get", side_effect=[requests.Timeout(), requests.Timeout(), requests.Timeout(), response]):
        result = scraper._download_best_fr(
            [("first.csv", "https://example.test/first"), ("second.csv", "https://example.test/second")]
        )
    assert result == "valid measurement"


def test_review_failure_still_processes_later_reviews_and_reports_incomplete(tmp_path, monkeypatch):
    monkeypatch.setattr(scraper, "HEADPHONES_ROOT", str(tmp_path))
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    monkeypatch.setattr(
        scraper, "fetch_headphone_index", lambda: [ENTRY, {**ENTRY, "Model": "AR3000"}]
    )
    monkeypatch.setattr(
        scraper, "_find_attachments", lambda _: [("response.csv", "https://example.test/data")]
    )
    calls = iter([RuntimeError("connection lost"), "frequency,spl\n100,80\n"])

    def download(_attachments):
        result = next(calls)
        if isinstance(result, Exception):
            raise result
        return result

    monkeypatch.setattr(scraper, "_download_best_fr", download)
    with pytest.raises(RuntimeError, match="refresh incomplete"):
        scraper.scrape_asr_headphones()
    assert (tmp_path / "Aune Audio AR3000/asr/frequency_response.csv").is_file()


def test_rescrape_replaces_an_incomplete_measurement(tmp_path, monkeypatch):
    monkeypatch.setattr(scraper, "HEADPHONES_ROOT", str(tmp_path))
    monkeypatch.setattr(scraper, "fetch_headphone_index", lambda: [ENTRY])
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    monkeypatch.setattr(
        scraper, "_find_attachments", lambda _: [("response.csv", "https://example.test/data")]
    )
    monkeypatch.setattr(scraper, "_download_best_fr", lambda _: "frequency,spl\n100,80\n")
    path = tmp_path / "Aune Audio AR9000/asr/frequency_response.csv"
    path.parent.mkdir(parents=True)
    path.write_text("frequency,spl\n")
    result = scraper.scrape_asr_headphones(rescrape_bad=True)
    assert result[0]["csv_downloaded"]
    assert path.read_text() == "frequency,spl\n100,80\n"


def test_review_request_retries_transient_network_errors(monkeypatch):
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    response = requests.Response()
    response.status_code = 200
    response._content = b'<article class="message message--post"></article>'
    with patch.object(scraper.requests, "get", side_effect=[requests.Timeout("temporary"), response]) as get:
        assert scraper._find_attachments("https://example.test/review") == []
    assert get.call_count == 2


def test_review_request_does_not_retry_a_permanent_http_error(monkeypatch):
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    response = requests.Response()
    response.status_code = 404
    with (
        patch.object(scraper.requests, "get", return_value=response) as get,
        pytest.raises(RuntimeError, match="404"),
    ):
        scraper._find_attachments("https://example.test/review")
    assert get.call_count == 1


def test_reports_unsupported_spreadsheet_in_measurement_archive(caplog):
    import io
    import zipfile

    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w") as zipped:
        zipped.writestr("response.xlsx", b"spreadsheet")
    assert scraper._extract_texts_from_zip(archive.getvalue()) == []
    assert "Spreadsheet measurement cannot be imported yet: response.xlsx" in caplog.text


def test_existing_truncated_frequency_range_is_retried(tmp_path, monkeypatch):
    monkeypatch.setattr(scraper, "HEADPHONES_ROOT", str(tmp_path))
    monkeypatch.setattr(scraper, "fetch_headphone_index", lambda: [ENTRY])
    monkeypatch.setattr(scraper.time, "sleep", lambda _: None)
    monkeypatch.setattr(
        scraper, "_find_attachments", lambda _: [("response.csv", "https://example.test/data")]
    )
    monkeypatch.setattr(scraper, "_download_best_fr", lambda _: "complete measurement")
    path = tmp_path / "Aune Audio AR9000/asr/frequency_response.csv"
    path.parent.mkdir(parents=True)
    path.write_text("Freq,dB\n" + "".join(f"{frequency},80\n" for frequency in range(20, 40)))
    assert not scraper.has_valid_csv("Aune Audio AR9000")
    result = scraper.scrape_asr_headphones(rescrape_bad=True)
    assert result[0]["csv_downloaded"]
    assert path.read_text() == "complete measurement"

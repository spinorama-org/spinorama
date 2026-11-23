"""Validate the ASR headphone index before using it to refresh local data."""


def validate_headphone_index(data: object) -> list[dict]:
    """Return the complete review list, rejecting malformed or truncated responses."""
    if not isinstance(data, dict):
        message = "ASR headphone index is empty or invalid"
        raise TypeError(message)
    entries = data.get("headphoneall")
    if data.get("success") is not True or not isinstance(entries, list) or not entries:
        message = "ASR headphone index is empty or invalid"
        raise ValueError(message)
    if not all(isinstance(entry, dict) for entry in entries):
        message = "ASR headphone index contains invalid reviews"
        raise ValueError(message)
    total = data.get("totalRecordCount")
    if total is not None and (
        isinstance(total, bool) or not str(total).isdigit() or int(total) != len(entries)
    ):
        message = f"ASR headphone index is incomplete: received {len(entries)}, reported {total}"
        raise ValueError(message)
    return entries

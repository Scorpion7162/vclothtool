"""Compare test assets by relative path and file contents."""
from hashlib import sha256


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def snapshot(folder):
    return {str(p.relative_to(folder)): digest(p) for p in folder.rglob("*") if p.is_file()}

import hashlib
import io
import json
from pathlib import Path
import runpy
import stat
import subprocess
import tarfile
import tempfile


STAGE_SOURCE = runpy.run_path(str(Path(__file__).with_name("pigeonmq-conflict-evidence.py")))["stage_source"]


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True).stdout


def commit(repo):
    git(repo, "-c", "commit.gpgSign=false", "commit", "-qm", "Pin fixture")
    return git(repo, "rev-parse", "HEAD").decode().strip()


def snapshot(root, repo, pin, name):
    out = root / name
    source = out / "staged"
    source.mkdir(parents=True)
    digest = STAGE_SOURCE(repo, source, pin, {}, out)
    manifest = (out / "source-snapshot.json").read_bytes()
    assert hashlib.sha256(manifest).hexdigest() == digest
    assert not (out / "source-blobs.stdout").exists()
    return source, manifest


def replay(root):
    repo = root / "repo"
    repo.mkdir()
    git(repo, "init", "-q", "--template=")
    git(repo, "config", "--local", "user.name", "CAAC")
    git(repo, "config", "--local", "user.email", "caac@example.invalid")
    nested = "src/nested.bin"
    executable = "tools/replay"
    expected = {
        nested: (0o644, b"committed\0binary\r\n"),
        executable: (0o755, b"#!/bin/sh\nprintf '%s\\n' '$Format:%H$'\n"),
    }
    for name, (mode, content) in expected.items():
        path = repo / name
        path.parent.mkdir()
        path.write_bytes(content)
        path.chmod(mode)
        git(repo, "add", "--", name)
        git(repo, "update-index", "--chmod=+x" if mode == 0o755 else "--chmod=-x", "--", name)
    pin = commit(repo)
    clean, clean_manifest = snapshot(root, repo, pin, "clean")

    info = repo / ".git/info"
    info.mkdir(exist_ok=True)
    (info / "attributes").write_text(f"{nested} export-ignore\n{executable} export-subst\n")
    (repo / nested).write_bytes(b"uncommitted replacement")
    archive = git(repo, "archive", "--format=tar", pin)
    with tarfile.open(fileobj=io.BytesIO(archive)) as files:
        assert nested not in files.getnames()
        assert pin.encode() in files.extractfile(executable).read()
    dirty, dirty_manifest = snapshot(root, repo / "src", pin, "local-attributes")

    assert clean_manifest == dirty_manifest
    manifest = json.loads(dirty_manifest)
    assert manifest["source_commit"] == pin
    assert len(manifest["files"]) == len(expected)
    for entry in manifest["files"]:
        name = entry["path"]
        mode, content = expected[name]
        assert entry["mode"] == f"100{mode:o}"
        assert entry["git_blob"] == git(repo, "rev-parse", f"{pin}:{name}").decode().strip()
        assert entry["sha256"] == hashlib.sha256(content).hexdigest()
        for source in (clean, dirty):
            path = source / name
            assert path.read_bytes() == content
            assert stat.S_IMODE(path.stat().st_mode) == mode
    print("PASS pinned source keeps nested bytes, executable mode and manifest across local export changes")

    git(repo, "-c", "tag.gpgSign=false", "tag", "-am", "Fixture tag", "fixture-tag", pin)
    tag = git(repo, "rev-parse", "fixture-tag").decode().strip()
    git(repo, "update-index", "--add", "--cacheinfo",
        f"120000,{manifest['files'][0]['git_blob']},unsupported-link")
    linked = commit(repo)
    for name, revision, message in [
        ("tag", tag, "must be a commit"),
        ("unsupported", linked, "Unsupported pinned tree entry unsupported-link"),
    ]:
        try:
            snapshot(root, repo, revision, name)
        except ValueError as error:
            assert message in str(error), error
        else:
            raise AssertionError(f"Accepted {name} as a source snapshot")
        assert not (root / name / "source-snapshot.json").exists()
    print("PASS pinned source rejects tags and unsupported tree entries")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="caac-pigeonmq-snapshot-test-") as directory:
        replay(Path(directory))

from gauntlet.scope import check


def test_allowlist_accepts_recursive_glob():
    report = check(
        ["src/a.py", "src/lib/b.py", "README.md"],
        paths=["src/**/*.py", "README.md"],
        max_files=5,
    )
    assert report.violation is False
    assert report.outside == []
    assert report.allowed == ["README.md", "src/a.py", "src/lib/b.py"]


def test_outside_scope_and_max_files_are_reported():
    report = check(
        ["src/a.py", "src/b.py", "etc/secret.py", "etc/other.txt"],
        paths=["src/**/*.py"],
        max_files=2,
    )
    assert report.violation is True
    assert report.outside == ["etc/other.txt", "etc/secret.py"]
    assert "too many files: 4 > 2" in report.reason


def test_empty_paths_means_no_path_restriction():
    report = check(["a.py", "b.txt"], paths=[], max_files=5)
    assert report.violation is False


def test_duplicate_files_counted_once():
    report = check(["a.py", "a.py"], paths=[], max_files=1)
    assert report.violation is False
    assert report.files == ["a.py"]

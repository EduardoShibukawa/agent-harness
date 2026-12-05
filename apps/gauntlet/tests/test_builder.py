import subprocess

from gauntlet.builder import changed_files, git_diff, run_builder


def _git_repo(tmp_path):
    repo = tmp_path / "repo"
    repo.mkdir()
    (repo / "seed.txt").write_text("initial\n", encoding="utf-8")
    subprocess.run(["git", "init", "-q"], cwd=repo, check=True)
    subprocess.run(["git", "add", "."], cwd=repo, check=True)
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@e", "commit", "-qm", "init"],
        cwd=repo,
        check=True,
    )
    return repo


def test_run_builder_captures_exit_output_and_diff(tmp_path):
    repo = _git_repo(tmp_path)
    secret = "sk-" + "abcdefgh1234"
    result = run_builder(f"printf '{secret}\\n' >> new.txt; exit 0", repo)
    assert result.exit_code == 0
    assert secret not in result.excerpt  # redaction
    assert "new.txt" in result.files
    assert "new.txt" in result.patch


def test_changed_files_includes_untracked(tmp_path):
    repo = _git_repo(tmp_path)
    (repo / "untracked.py").write_text("x = 1\n", encoding="utf-8")
    assert "untracked.py" in changed_files(repo)


def test_git_diff_includes_untracked_content(tmp_path):
    repo = _git_repo(tmp_path)
    (repo / "added.txt").write_text("hello\n", encoding="utf-8")
    assert "hello" in git_diff(repo)


def test_run_builder_injects_round_and_feedback(tmp_path):
    repo = _git_repo(tmp_path)
    out = tmp_path / "env.txt"
    result = run_builder(
        f'printf \'%s|%s\' "$GAUNTLET_ROUND" "$GAUNTLET_FEEDBACK" > {out}',
        repo,
        feedback="FIXME",
        round_number=2,
    )
    assert result.exit_code == 0
    assert out.read_text(encoding="utf-8") == "2|FIXME"


def test_run_builder_timeout_is_captured(tmp_path):
    repo = _git_repo(tmp_path)
    result = run_builder("sleep 2", repo, timeout_seconds=0.1)
    assert result.exit_code == 124

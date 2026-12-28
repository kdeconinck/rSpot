# =====================================================================================================================
# == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
# == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
# =====================================================================================================================
"""Exercise release workflow scripts against temporary Git repositories."""
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest

WORKFLOW = Path(__file__).resolve().parents[1] / 'workflows/docker.yml'


def workflow_script(name):
    step = WORKFLOW.read_text().split(f'      - name: {name}\n', 1)[1]
    lines = step.split('        run: |\n', 1)[1].splitlines()
    end = next((index for index, line in enumerate(lines) if line and not line.startswith('          ')), len(lines))
    return textwrap.dedent('\n'.join(lines[:end]))


class ReleaseTests(unittest.TestCase):
    """Verify version selection and tag creation through workflow commands."""

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.git('init', '--initial-branch=main')
        self.git('config', 'user.name', 'Release tests')
        self.git('config', 'user.email', 'release@example.com')
        (self.root / 'app').mkdir()
        self.before = self.commit_version('0.0.1-beta1')

    def git(self, *arguments):
        return subprocess.check_output(['git', *arguments], cwd=self.root, text=True, stderr=subprocess.DEVNULL).strip()

    def commit_version(self, version):
        (self.root / 'app/Cargo.toml').write_text(f'[workspace.package]\nversion = "{version}"\n')
        self.git('add', 'app/Cargo.toml')
        self.git('commit', '--allow-empty', '-m', f'Use {version}')
        return self.git('rev-parse', 'HEAD')

    def detect(self, before=None):
        output = self.root / 'output'
        output.write_text('')
        environment = dict(os.environ, BEFORE=self.before if before is None else before,
                           GITHUB_SHA=self.git('rev-parse', 'HEAD'), GITHUB_OUTPUT=str(output))
        result = subprocess.run(['bash', '-e', '-c', workflow_script('Read and compare Cargo versions')],
                                cwd=self.root, env=environment, capture_output=True, text=True)
        return result.returncode, output.read_text(), result.stderr

    def test_detect_changed_version_selects_prefixed_tag(self):
        # Arrange.
        self.commit_version('0.0.2-beta1')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertEqual((code, output, error), (0, 'tag=v0.0.2-beta1\n', ''))

    def test_detect_unchanged_version_skips_release(self):
        # Arrange.
        manifest = self.root / 'app/Cargo.toml'
        manifest.write_text(manifest.read_text() + 'edition = "2024"\n')
        self.git('add', 'app/Cargo.toml')
        self.git('commit', '-m', 'Change edition')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertEqual((code, output, error), (0, '', ''))

    def test_detect_manual_run_selects_current_version(self):
        # Arrange / Act.
        code, output, error = self.detect(before='')
        # Assert.
        self.assertEqual((code, output, error), (0, 'tag=v0.0.1-beta1\n', ''))

    def test_detect_initial_push_selects_current_version(self):
        # Arrange / Act.
        code, output, error = self.detect(before='0' * 40)
        # Assert.
        self.assertEqual((code, output, error), (0, 'tag=v0.0.1-beta1\n', ''))

    def test_detect_build_metadata_rejects_docker_incompatible_version(self):
        # Arrange.
        self.commit_version('0.0.2+build1')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertTrue(code != 0 and not output and 'cannot be represented as a Docker tag' in error)

    def test_detect_existing_tag_on_current_commit_allows_retry(self):
        # Arrange.
        self.commit_version('0.0.2')
        self.git('tag', 'v0.0.2')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertEqual((code, output, error), (0, 'tag=v0.0.2\n', ''))

    def test_detect_existing_tag_on_other_commit_rejects_reused_version(self):
        # Arrange.
        self.git('tag', 'v0.0.2')
        self.commit_version('0.0.2')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertTrue(code != 0 and not output and 'already belongs to another commit' in error)

    def test_tag_repeated_release_preserves_remote_commit(self):
        # Arrange.
        remote = self.root / 'remote.git'
        self.git('init', '--bare', str(remote))
        self.git('remote', 'add', 'origin', str(remote))
        commit = self.git('rev-parse', 'HEAD')
        environment = dict(os.environ, RELEASE_TAG='v0.0.1-beta1', GITHUB_SHA=commit)
        script = workflow_script('Create version tag')
        # Act.
        for _ in range(2):
            subprocess.run(['bash', '-e', '-c', script], cwd=self.root, env=environment,
                           check=True, capture_output=True, text=True)
        # Assert.
        self.assertEqual(self.git('--git-dir', str(remote), 'rev-parse', 'refs/tags/v0.0.1-beta1'), commit)

    def test_tag_conflicting_release_preserves_existing_tag(self):
        # Arrange.
        self.git('tag', 'v0.0.1-beta1')
        self.commit_version('0.0.2')
        environment = dict(os.environ, RELEASE_TAG='v0.0.1-beta1', GITHUB_SHA=self.git('rev-parse', 'HEAD'))
        # Act.
        result = subprocess.run(['bash', '-e', '-c', workflow_script('Create version tag')],
                                cwd=self.root, env=environment, capture_output=True, text=True)
        # Assert.
        self.assertTrue(result.returncode != 0 and self.git('rev-parse', 'refs/tags/v0.0.1-beta1') == self.before)

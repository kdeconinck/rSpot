# =====================================================================================================================
# == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
# == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
# =====================================================================================================================
"""Exercise binary release workflow scripts against temporary Git repositories."""
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import textwrap
import unittest

WORKFLOW = Path(__file__).resolve().parents[1] / 'workflows/binaries.yml'


def workflow_script(name):
    step = WORKFLOW.read_text().split(f'      - name: {name}\n', 1)[1]
    lines = step.split('        run: |\n', 1)[1].splitlines()
    end = next((index for index, line in enumerate(lines) if line and not line.startswith('          ')), len(lines))
    return textwrap.dedent('\n'.join(lines[:end]))


class BinaryReleaseTests(unittest.TestCase):
    """Verify version detection, checksum generation, tagging, and release publishing."""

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

    def stub_gh(self, exists):
        bin_dir = self.root / 'bin'
        bin_dir.mkdir(exist_ok=True)
        log = self.root / 'gh.log'
        log.write_text('')
        view_code = 0 if exists else 1
        script = bin_dir / 'gh'
        script.write_text(textwrap.dedent(f'''\
            #!/usr/bin/env bash
            printf '%s\\n' "$*" >> "{log}"
            if [ "$1" = "release" ] && [ "$2" = "view" ]; then
              exit {view_code}
            fi
            '''))
        script.chmod(script.stat().st_mode | stat.S_IEXEC)
        return bin_dir, log

    def publish(self, tag, exists):
        dist = self.root / 'dist'
        dist.mkdir(exist_ok=True)
        (dist / 'rspot-test.tar.gz').write_bytes(b'archive')
        bin_dir, log = self.stub_gh(exists=exists)
        environment = dict(os.environ, RELEASE_TAG=tag, GITHUB_SHA=self.git('rev-parse', 'HEAD'),
                           PATH=f'{bin_dir}{os.pathsep}{os.environ["PATH"]}')
        subprocess.run(['bash', '-e', '-c', workflow_script('Publish GitHub Release')],
                       cwd=self.root, env=environment, check=True, capture_output=True, text=True)
        return log.read_text().splitlines()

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

    def test_detect_build_metadata_rejects_docker_incompatible_version(self):
        # Arrange.
        self.commit_version('0.0.2+build1')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertTrue(code != 0 and not output and 'cannot be represented as a Docker tag' in error)

    def test_detect_existing_tag_on_other_commit_rejects_reused_version(self):
        # Arrange.
        self.git('tag', 'v0.0.2')
        self.commit_version('0.0.2')
        # Act.
        code, output, error = self.detect()
        # Assert.
        self.assertTrue(code != 0 and not output and 'already belongs to another commit' in error)

    def test_checksums_generation_sorts_archive_digests(self):
        # Arrange.
        dist = self.root / 'dist'
        dist.mkdir()
        (dist / 'rspot-b.zip').write_bytes(b'beta')
        (dist / 'rspot-a.tar.gz').write_bytes(b'alpha')
        # Act.
        subprocess.run(['bash', '-e', '-c', workflow_script('Generate SHA-256 checksums')],
                       cwd=self.root, check=True, capture_output=True, text=True)
        # Assert.
        entries = [line.split()[1] for line in (dist / 'SHA256SUMS').read_text().splitlines()]
        self.assertEqual(entries, ['rspot-a.tar.gz', 'rspot-b.zip'])

    def test_tag_concurrent_same_commit_push_succeeds(self):
        # Arrange.
        remote = self.root / 'remote.git'
        self.git('init', '--bare', str(remote))
        self.git('remote', 'add', 'origin', str(remote))
        commit = self.git('rev-parse', 'HEAD')
        self.git('tag', '-a', 'v0.0.1-beta1', commit, '-m', 'Existing release tag')
        self.git('push', 'origin', 'refs/tags/v0.0.1-beta1')
        self.git('tag', '-d', 'v0.0.1-beta1')
        environment = dict(os.environ, RELEASE_TAG='v0.0.1-beta1', GITHUB_SHA=commit)
        # Act.
        subprocess.run(['bash', '-e', '-c', workflow_script('Create version tag')],
                       cwd=self.root, env=environment, check=True, capture_output=True, text=True)
        # Assert.
        self.assertEqual(self.git('--git-dir', str(remote), 'rev-parse', 'refs/tags/v0.0.1-beta1^{commit}'), commit)

    def test_tag_concurrent_different_commit_push_fails(self):
        # Arrange.
        remote = self.root / 'remote.git'
        self.git('init', '--bare', str(remote))
        self.git('remote', 'add', 'origin', str(remote))
        self.git('tag', 'v0.0.1-beta1', self.before)
        self.git('push', 'origin', 'refs/tags/v0.0.1-beta1')
        self.git('tag', '-d', 'v0.0.1-beta1')
        new_commit = self.commit_version('0.0.2')
        environment = dict(os.environ, RELEASE_TAG='v0.0.1-beta1', GITHUB_SHA=new_commit)
        # Act.
        result = subprocess.run(['bash', '-e', '-c', workflow_script('Create version tag')],
                                cwd=self.root, env=environment, capture_output=True, text=True)
        # Assert.
        self.assertNotEqual(result.returncode, 0)

    def test_publish_prerelease_tag_creates_prerelease(self):
        # Arrange / Act.
        calls = self.publish('v0.5.0-beta1', exists=False)
        # Assert.
        self.assertTrue(any('release create v0.5.0-beta1' in call and '--prerelease' in call for call in calls))

    def test_publish_stable_tag_creates_regular_release(self):
        # Arrange / Act.
        calls = self.publish('v0.5.0', exists=False)
        # Assert.
        self.assertTrue(any('release create v0.5.0' in call and '--prerelease' not in call for call in calls))

    def test_publish_existing_release_uploads_with_clobber(self):
        # Arrange / Act.
        calls = self.publish('v0.5.0-beta1', exists=True)
        # Assert.
        self.assertTrue(any('release upload v0.5.0-beta1 --clobber' in call for call in calls))

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { displayVersion } from '../src/build-identity.ts';

const build = (version, commit, channel = 'dev') => ({ version, commit, channel, dirty: false });

test('dev builds drop the commit metadata that the commit row already shows', () => {
  assert.equal(displayVersion(build('0.1.0-dev.134+9465784', '9465784')), '0.1.0-dev.134');
});

test('local dirty builds keep their dirty marker', () => {
  assert.equal(displayVersion(build('0.1.0-local+dirty', '9465784', 'local')), '0.1.0-local+dirty');
});

test('a build without a commit keeps its whole version', () => {
  assert.equal(displayVersion(build('0.1.0-local', null, 'local')), '0.1.0-local');
});

test('stable builds keep the plain release version', () => {
  assert.equal(displayVersion(build('0.1.0', '9465784', 'stable')), '0.1.0');
});

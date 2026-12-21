import assert from 'node:assert/strict';
import { it } from 'node:test';
import { createDemoFixture } from '../src/main/demo';
import { showDemoTour } from '../src/renderer/demo-tour';

it('shows the CAN-100 tour only in its demo session', async () => {
  const { connection } = await createDemoFixture();
  assert.equal(showDemoTour(true, [connection]), true);
  assert.equal(showDemoTour(false, [connection]), false);
  assert.equal(showDemoTour(true, []), false);
  assert.equal(showDemoTour(true, [{ id: 'offline' }]), false);
});

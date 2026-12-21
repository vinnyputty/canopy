import { app, session } from 'electron';
import { Updates } from '../../src/main/updates';
import { join } from 'node:path';

const { createProfile } = require(
  join(process.resourcesPath, 'review-profile.cjs'),
);
const directory: string = createProfile();
delete process.env.CANOPY_USER_DATA;
app.setPath('userData', directory);
app.setPath('sessionData', directory);
const { launch } =
  require('../../src/main/app') as typeof import('../../src/main/app');
const { reviewFixture, largeReviewFixture } =
  require('./review-data') as typeof import('./review-data');
app.commandLine.appendSwitch('disable-background-networking');
app.whenReady().then(() => {
  session.defaultSession.webRequest.onBeforeRequest(
    { urls: ['https://*/*', 'http://*/*'] },
    (_, reply) => reply({ cancel: true }),
  );
});
launch(
  async (storage) => ({
    ...(process.env.CANOPY_LARGE_TREE === '1'
      ? largeReviewFixture(
          require(join(process.resourcesPath, 'large-tree.json')),
        )
      : reviewFixture(require('../../native/fixtures/github.json'))),
    updates: new Updates(
      storage,
      app.getVersion(),
      process.platform,
      process.arch,
      false,
      async () => {
        throw new Error('Offline review');
      },
    ),
  }),
  true,
);

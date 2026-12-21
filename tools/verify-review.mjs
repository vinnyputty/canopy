import { resolve } from 'node:path';
import { verify } from './review-pair.mjs';
try {
  if (process.argv.length !== 4)
    throw new Error('expected <manifest> <sha256>');
  verify(
    resolve(process.env.BUILD_WORKSPACE_DIRECTORY, process.argv[2]),
    process.argv[3],
  );
  console.log('Review pair verified');
} catch (error) {
  console.error('Review verification failed:', error.message);
  process.exitCode = 1;
}

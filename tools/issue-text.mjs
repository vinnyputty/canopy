import { isDeepStrictEqual } from 'node:util';
import { createRequire } from 'node:module';
import { LONGEST_REQUEST } from './jira-tree.mjs';

const { documentText } = import.meta.bundled
  ? await import('../src/main/adf.ts')
  : createRequire(import.meta.url)('../src/main/adf.ts');
const { plainDocument, textDocument } = import.meta.bundled
  ? await import('../src/main/authoring.ts')
  : createRequire(import.meta.url)('../src/main/authoring.ts');

export const TEXT_ACTIONS = [
  'description',
  'save-description',
  'comment-mark',
  'comment',
  'comment-check',
];

const LONGEST_GITHUB = 65536;
const LONGEST_JIRA = 32767;
const PAGE = 100;
const MAX_PAGES = 10;
const MAX_SEEN = 1000;
/** How far two clocks of one provider may be apart. */
const MARGIN = 5 * 60 * 1000;
/** A provider can still add a comment this long after its request ended. */
const SETTLED = 60 * 1000;

const isId = (value) =>
  typeof value === 'string' && /^[1-9]\d{0,19}$/.test(value);
const isText = (value) => typeof value === 'string' && !value.includes('\0');
const fits = (value, github) =>
  github ? [...value].length <= LONGEST_GITHUB : value.length <= LONGEST_JIRA;
const isMark = (mark) =>
  Number.isSafeInteger(mark?.time) &&
  mark.time > 0 &&
  Array.isArray(mark.seen) &&
  mark.seen.length <= MAX_SEEN &&
  mark.seen.every(isId);

/** What a request asks for. Throws if it isn't something Canopy may ask a provider. */
export function parseText(request, github) {
  const { action, id, original, value, checkOnly, author, mark } = request;
  const isAuthor = github
    ? isId(author)
    : typeof author === 'string' && /^[^\s\p{Cc}]{1,255}$/u.test(author);
  const isComment = () => isText(value) && value.trim() && fits(value, github);
  const valid = {
    description: () => true,
    'save-description': () =>
      isText(original) &&
      isText(value) &&
      fits(value, github) &&
      typeof checkOnly === 'boolean',
    'comment-mark': () => isAuthor,
    comment: () => isAuthor && isComment() && isMark(mark),
    'comment-check': () => isAuthor && isComment() && isMark(mark),
  };
  if (!isId(id) || !valid[action]()) throw Error();
  return { action, original, value, checkOnly, author, mark };
}

/** Whether two texts differ at most in how lines end and in blank space at the very end. */
const isSame = (a, b) => {
  const plain = (text) =>
    text.replace(/\r\n/g, '\n').replace(/[ \t\r\n]+$/, '');
  return a !== null && b !== null && plain(a) === plain(b);
};

/** The runs of text and line breaks in each paragraph, however Jira split up the text. */
function paragraphs(document) {
  return (document.content ?? []).map(({ type, content = [] }) => {
    if (type !== 'paragraph') throw Error();
    const runs = [];
    for (const { type, text } of content) {
      if (type === 'hardBreak') runs.push(null);
      else if (type !== 'text') throw Error();
      else if (typeof runs.at(-1) === 'string') runs.push(runs.pop() + text);
      else runs.push(text);
    }
    return runs;
  });
}

/** A Jira document without the IDs that its editor gives to text by itself. */
function withoutIds(node) {
  if (!node || typeof node !== 'object') return node;
  const { attrs, ...rest } = node;
  const own =
    ['paragraph', 'text', 'hardBreak'].includes(node.type) &&
    attrs &&
    Object.keys(attrs).join() === 'localId';
  const plain = own ? rest : { ...node };
  if (Array.isArray(plain.content))
    plain.content = plain.content.map(withoutIds);
  return plain;
}

/** The text of a Jira description, or null if saving that text would change anything else. */
export function plainText(raw) {
  if (raw === null) return '';
  const document = withoutIds(raw);
  if (!plainDocument(document) || document.type !== 'doc') return null;
  try {
    const found = paragraphs(document);
    const text = found
      .map((runs) => runs.map((run) => run ?? '\n').join(''))
      .join('\n\n');
    return !text || isDeepStrictEqual(paragraphs(textDocument(text)), found)
      ? text
      : null;
  } catch {
    return null;
  }
}

/**
 * Reads or saves the description of one issue, adds a comment, or looks for one that was sent.
 *
 * Takes the same tools as `runTask` in issue-fields.mjs.
 */
export async function runText(
  { action, original, value, checkOnly, author, mark },
  { github, url, headers, fetch, readIssue, fail, reason, renew },
) {
  const send = (method, path, body) =>
    fetch(url + path, {
      method,
      headers: { ...headers, 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
  /** Only a refusal says that nothing was saved. */
  const isRefusal = ({ status }) =>
    status !== undefined &&
    ['denied', 'expired', 'limited', 'refused'].includes(reason());

  async function readDescription() {
    const issue = await readIssue(url, headers, github, 'description');
    if (!github) {
      const found = issue.fields?.description;
      if (found === undefined) fail('unavailable');
      return plainText(found);
    }
    const text = issue.body === null ? '' : issue.body;
    if (typeof text !== 'string') throw Error();
    return text;
  }

  async function saveDescription() {
    const current = await readDescription();
    if (checkOnly || isSame(current, value) || !isSame(current, original))
      return current;
    let isAccepted = false;
    let isShown = false;
    try {
      const document = isSame(value, '') ? null : textDocument(value);
      const answer = await (github
        ? send('PATCH', '', { body: value })
        : send('PUT', '', { fields: { description: document } }));
      if (github) isShown = isSame((await answer.json())?.body ?? '', value);
      isAccepted = true;
    } catch (error) {
      if (isRefusal(error)) throw error;
    }
    renew();
    let now;
    try {
      now = await readDescription();
    } catch {
      fail('unknown');
    }
    // GitHub's answer can be newer than the read. If it left the text out too, nothing was saved.
    if (github && isAccepted && isSame(now, original))
      fail(isShown ? 'unknown' : 'denied');
    return now;
  }

  function parseComment(raw) {
    const comment = {
      id: String(raw.id),
      who: github ? raw.user?.id : raw.author?.accountId,
      created: Date.parse(github ? raw.created_at : raw.created),
      text: github ? String(raw.body ?? '') : documentText(raw.body),
    };
    if (!isId(comment.id) || !Number.isFinite(comment.created)) throw Error();
    comment.isOwn = String(comment.who) === author;
    return comment;
  }

  /**
   * This account's comments that are new since `since`, or since now, and the provider's time.
   * Fails unless it has read all of them.
   */
  async function readOwn(since) {
    const issue = await readIssue(url, headers, github, 'summary');
    let time;
    let reads = 0;
    const get = async (path) => {
      if (++reads > MAX_PAGES) fail('limited');
      const answer = await fetch(url + path, { headers });
      // A mark is as late as it can be and a check as early, so no wait looks longer than it was.
      time = since === undefined ? answer.date : (time ?? answer.date);
      if (!Number.isFinite(time)) throw Error();
      return answer.json();
    };
    const isNew = ({ created }) => created >= (since ?? time) - MARGIN;
    const found = [];
    // Newest first, so that a comment deleted in between can't push another one out of sight.
    if (github) {
      const read = async (page) => {
        const comments = await get(`/comments?per_page=${PAGE}&page=${page}`);
        if (!Array.isArray(comments) || comments.length > PAGE) throw Error();
        return comments.map(parseComment);
      };
      if (!Number.isSafeInteger(issue.comments) || issue.comments < 0)
        throw Error();
      let page = Math.max(1, Math.ceil(issue.comments / PAGE));
      let comments = await read(page);
      while (comments.length === PAGE) comments = await read(++page);
      found.push(...comments);
      while (page > 1 && (!comments.length || comments.some(isNew))) {
        comments = await read(--page);
        found.push(...comments);
      }
    } else {
      let total;
      do {
        const answer = await get(
          `/comment?startAt=${found.length}&maxResults=${PAGE}&orderBy=-created`,
        );
        const comments = answer.comments.map(parseComment);
        total ??= answer.total;
        if (
          !Number.isSafeInteger(total) ||
          answer.total !== total ||
          answer.startAt !== found.length ||
          found.length + comments.length > total
        )
          throw Error();
        found.push(...comments);
        if (found.some((c, i) => i && c.created > found[i - 1].created))
          throw Error();
      } while (found.length < total && isNew(found.at(-1)));
    }
    return { time, own: found.filter((c) => c.isOwn && isNew(c)) };
  }

  /** The ID of the comment that was sent after `mark`, or null if there is none for certain. */
  async function findSent() {
    const { time, own } = await readOwn(mark.time);
    const words = (text) => text.replace(/\s+/g, ' ').trim();
    const added = own.filter(({ id }) => !mark.seen.includes(id));
    const sent = added.find(({ text }) => words(text) === words(value));
    if (sent) return sent.id;
    // It may be the one that was sent, edited or changed by the provider.
    if (added.length) fail('another');
    if (time - mark.time < LONGEST_REQUEST + SETTLED) fail('unknown');
    return null;
  }

  async function addComment() {
    await readIssue(url, headers, github, 'summary');
    try {
      const answer = await (github
        ? send('POST', '/comments', { body: value })
        : send('POST', '/comment', { body: textDocument(value) }));
      const id = String((await answer.json())?.id);
      if (isId(id)) return id;
    } catch (error) {
      if (isRefusal(error)) throw error;
    }
    renew();
    let id;
    try {
      id = await findSent();
    } catch {
      /* Whether it was added is still unknown. */
    }
    return id ?? fail('unknown');
  }

  if (action === 'description') {
    const text = await readDescription();
    if (!github) {
      const { fields } = await (
        await fetch(url + '/editmeta', { headers })
      ).json();
      if (!fields?.description?.operations?.includes('set'))
        fail('unavailable');
    }
    return { text };
  }
  if (action === 'save-description') return { text: await saveDescription() };
  if (action === 'comment-check') return { added: await findSent() };
  if (action === 'comment') return { added: await addComment() };
  const { time, own } = await readOwn();
  if (own.length > MAX_SEEN) fail('limited');
  return { time, seen: own.map(({ id }) => id) };
}

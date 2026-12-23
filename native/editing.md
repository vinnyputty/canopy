# Editing and authoring in the native study

[Try a title or summary change](README.md#try-a-title-or-summary-change) with bundled data. The trial stores confirmed changes in memory under the provider, account, project and native issue ID. All occurrences of the same issue share the change. An equal number in another project or account stays independent.

## Saved accounts

On macOS, [enable edits](README.md#edit-a-live-title-or-summary) for a saved GitHub or Jira account to change a real issue. The pilot checks the issue ID and current value before submitting a title or summary. It reads the issue again before reporting success. If a request times out, **Check** only reads. The pilot never automatically resubmits an uncertain write.

Two people can still overwrite one another if an edit lands between the last read and the write. The check and update are separate requests. The pilot leaves the tree alone while the editor is open. Editing is off while a tree is [out of date](README.md#how-trees-stay-current), while you're offline or signed out, and while the provider asks Canopy to slow down. Refresh before editing a busy issue. Disconnecting or quitting leaves confirmed provider changes in place.

## Saving and recovery

Access to the trial starts read-only. Enabling edits applies to that connection until disconnect. A save checks access, the selected issue and the original field value again. Only a confirmed value updates the tree, saved tabs, history and Next tasks.

The replay exercises both editors. Tests inject permission loss, concurrent changes, timeouts and failed reads. These are the outcomes to check.

| Result                                                | What happens                                                                                                                                                                                    |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Empty or multiline value                              | The editor keeps the text and asks for a single nonempty line.                                                                                                                                  |
| Permission lost                                       | The editor keeps the text and refuses the save. Cancel and reconnect.                                                                                                                           |
| Offline, signed out or waiting for a request limit    | The editor keeps the text and says that the change was not sent, and why. **Retry** sends it once you're back online or the wait is over. If your sign-in expired, copy the text and reconnect. |
| Current value differs from the original and the draft | The editor shows the current value beside the draft. Review the difference. Cancel and refresh before starting another edit.                                                                    |
| Timeout, requested value confirmed                    | The trial accepts the change once. It sends no second write.                                                                                                                                    |
| Timeout, original value confirmed                     | **Retry** lets you submit again. The trial checks the current value first.                                                                                                                      |
| Outcome unknown                                       | **Check** reads again without submitting. Save stays unavailable until the read settles the outcome.                                                                                            |

The simulation makes no claims about live write permissions or provider timing. Invalid transitions and partial bulk results remain [Electron acceptance cases](../docs/workspace.md#bulk-triage). The native app offers neither action.

## Provider operations

The comparison uses the existing [Jira](../docs/jira.md), [GitHub](../docs/github.md) and [workspace](../docs/workspace.md) behavior. Each decision applies to the native study. Electron keeps its existing controls.

| Operation                                                  | Decision                   | Why                                                                                                                                                                                                      |
| ---------------------------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Jira summary                                               | Pilot and simulation       | Correct a short summary while reviewing the tree. Confirm the value before showing it in other views.                                                                                                    |
| GitHub title                                               | Pilot and simulation       | Rename the selected issue and see the result in its repository and linked rows.                                                                                                                          |
| Jira transitions                                           | Defer                      | Transition choices depend on the current workflow, destination and required fields. A partially completed path needs a fresh status check.                                                               |
| GitHub close and reopen                                    | Defer                      | Changing completion affects Next tasks and can trigger repository automation. Verify permissions, closure reason and competing updates first.                                                            |
| Jira priority                                              | Defer                      | The project controls which priorities an issue can use. A displayed value alone supplies no edit choices.                                                                                                |
| Jira assignee                                              | Defer                      | Search results need an issue-specific eligibility check, including for self-assignment.                                                                                                                  |
| Jira sibling ranking                                       | Defer                      | Moving work changes team order. It needs Rank access, a complete sibling list and recovery from partial moves.                                                                                           |
| Jira labels, due date, components and fix versions         | Defer                      | Edit screens and allowed values vary by project and issue type.                                                                                                                                          |
| GitHub assignees                                           | Defer                      | Verify repository eligibility and preserve the other assignees when changing one person.                                                                                                                 |
| GitHub labels                                              | Defer                      | Changes need repository-specific choices and a fresh check for labels added by someone else.                                                                                                             |
| GitHub milestones                                          | Defer                      | A successful response can omit the requested milestone. Verify the result with a separate read.                                                                                                          |
| GitHub priority and sibling rank                           | Unsupported                | The GitHub trial has neither a Jira priority field nor a Jira Rank operation.                                                                                                                            |
| Bulk assignment, status and priority                       | Defer                      | Each issue needs its own eligibility and outcome. A retry must skip confirmed successes. Keep Electron’s [preview and partial-result workflow](../docs/workspace.md#bulk-triage) as the acceptance case. |
| Issue relationships                                        | Keep reading, defer writes | Blocker direction helps choose work. Changing a dependency affects another issue and needs separate permission and readback on both sides.                                                               |
| Jira parent change                                         | Defer                      | Verify project, hierarchy level, ancestry and the effect on descendants immediately before applying.                                                                                                     |
| GitHub parent change or removal                            | Defer                      | Missing ancestor data can conceal a cycle. Verify access to both repositories and confirm the resulting parent.                                                                                          |
| Jira child creation                                        | Defer                      | The next level and required fields depend on the parent project. A timeout can leave an existing child whose key the user has yet to see.                                                                |
| GitHub sub-issue creation                                  | Defer                      | Creation and linking can succeed separately. Preserve the created key and retry only the missing link.                                                                                                   |
| Project moves, repository transfers and issue type changes | Website only               | These operations can change identity, workflow or access beyond the selected root.                                                                                                                       |
| Deletion                                                   | Exclude                    | Removing an issue is outside the study’s goal of choosing the next task.                                                                                                                                 |

## Reading and editing issue content

The native reader shows GitHub Markdown as literal text. For Jira, it extracts text, mentions and line breaks from supported Atlassian Document Format blocks. It leaves out formatting marks and media. A readable preview can lose information, so saving that preview over the original document would be unsafe.

| Component                                                       | What it supports                                                                                | Decision                                                                                                                             |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| GPUI Kit Input                                                  | Single-line editing, selection, keyboard input and a named text field in the accessibility tree | Use for short, plain fields.                                                                                                         |
| GPUI Kit Textarea                                               | Multiline plain text, wrapping and a multiline accessibility role                               | Suitable for plain text. It needs a separate document model to preserve rich Jira content.                                           |
| GPUI Kit Editor                                                 | Source editing, syntax highlighting and code navigation                                         | Reconsider for Markdown source if users need it. It adds complexity for short fields and cannot preserve a Jira document on its own. |
| [Electron’s authoring panel](../src/renderer/RichAuthoring.tsx) | Preserves Markdown source and edits Jira text runs with the original document alongside them    | Keep as the reference for formatting and recovery. Its React controls need a browser environment.                                    |

A custom rich editor would also need keyboard selection, undo, input method support and screen-reader testing across text runs. Keep rich edits on the provider website until the [accessibility review](https://github.com/vinnyputty/canopy/issues/166) and lossless round-trip tests cover those cases.

## When to use the website

For real issues, open the correct repository or Jira site in your browser and verify the account and issue key. The trial keys are synthetic. The app opens no external links and passes no credentials to a browser.

| Content                                 | Decision                      | Where to work                                                                                                                                                                                                           |
| --------------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GitHub descriptions and comments        | Read only                     | Use GitHub to preview and edit Markdown, post or edit comments, and check whether a conversation is locked.                                                                                                             |
| Jira descriptions and comments          | Read only                     | Use Jira to change formatting, mentions, tables and embedded media, or to post or edit a comment. Check comment visibility there before posting.                                                                        |
| Links                                   | Read issue relationships only | Follow a blocker inside the trial. Use the provider page to inspect external destinations or edit links in text.                                                                                                        |
| Drafts                                  | Defer persistence             | Only the open title or summary field holds unsaved text. Use Electron’s [account-scoped drafts](../docs/github.md#rich-authoring) for longer work. Review recovery and privacy before storing drafts in the native app. |
| Attachment metadata, access and uploads | Website only                  | Open the issue’s attachments in the browser. Check the filename, account and audience before downloading or uploading. The trial never fetches attachment contents.                                                     |

These decisions cover [provider edits](https://github.com/vinnyputty/canopy/issues/169) and [authoring](https://github.com/vinnyputty/canopy/issues/170). The [daily-use checks](acceptance.md#daily-use-pilot) cover one live save and restoration on each provider. Recheck [connection permissions](https://github.com/vinnyputty/canopy/issues/172) and [local recovery](https://github.com/vinnyputty/canopy/issues/167) before expanding access.

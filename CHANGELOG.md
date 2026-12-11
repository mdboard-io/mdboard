# Changelog

## [0.2028.0] - 2026-12-11

### Added
- Optimise agent token consumption without sacrificing mdBoard quality or usability ([#1325](changelog/R1325.md))
- Perf: board-wide scan cost on every command (umbrella) ([#1320](changelog/R1320.md))
- Perf P4: optional long-lived daemon ([#1319](changelog/R1319.md))
- Perf P3: pack event storage ([#1318](changelog/R1318.md))
- Perf P2: persistent board index/cache ([#1317](changelog/R1317.md))
- Perf P1: batch transitions in one invocation ([#1316](changelog/R1316.md))

- Perf P0: load the board once per command and share the model ([#1315](changelog/R1315.md))

### Fixed
- Fix: site deploy.sh rsyncs the caller's working directory with --delete and prunes receiver-only files ([#1314](changelog/R1314.md))
- Fix: site Caddy access log persists the OIDC authorization code and state in request>uri ([#1313](changelog/R1313.md))
- Fix: site Preview-mode switch is build-time only and the deployment template advertises it as runtime configuration ([#1312](changelog/R1312.md))
- Fix: driver append_changelog moves text after `## [0.2029.0] - 2026-12-11` onto the generated bullet ([#1311](changelog/R1311.md))
- Fix: core Completed-batch report path is unvalidated and may escape the board ([#1310](changelog/R1310.md))
- Fix: core Vote validation accepts a guardian veto that contradicts the recorded outcome ([#1309](changelog/R1309.md))
- Fix: cli changelog check inspects only the first link per line, so later private-card links pass the privacy gate ([#1308](changelog/R1308.md))
- Fix: cli Schema migration commits actors.toml without the schema bump, leaving HEAD unloadable ([#1307](changelog/R1307.md))
- Fix: cli Generated view writes follow symlinks and overwrite files outside the project ([#1306](changelog/R1306.md))
- Fix: cli changelog show --since/--until never matches release headings written by the tool ([#1305](changelog/R1305.md))
- Fix: cli update --accept-migration writes an unvalidated guardian e-mail and reports success ([#1304](changelog/R1304.md))
- Fix: actions Archived cards can still be relabeled and linked: label writers and create_follow_up skip the archive freeze ([#1302](changelog/R1302.md))
- Fix: actions Complete does not re-check child tasks, so a task reopened during handover is stranded in a completed batch ([#1301](changelog/R1301.md))

- Fix: actions A failed refine-event write during split or follow-up leaves a one-sided link and an unloadable board ([#1300](changelog/R1300.md))


## [0.2027.0] - 2026-12-10

### Added
- Fix: redact the fixture literal from the #1323 release note ([#1324](changelog/R1324.md))

- Fix: redact the secret-shaped example from the #1322 changelog ([#1323](changelog/R1323.md))


## [0.2026.0] - 2026-12-10

### Added

- Fix: mirror false positive on the secret-scan test fixture ([#1322](changelog/R1322.md))


## [0.2025.0] - 2026-12-10

### Added
- Version pin in mdboard.toml silently drifts from MDBOARD ([#1243](changelog/R1243.md))
- Governance deadlock: guardian/actor e-mail mismatch locks out every governance-gated command ([#1242](changelog/R1242.md))
- Automatic story/epic/task/docu/tech-debt labels from the questionnaire outcome ([#1208](changelog/R1208.md))
- Follow-up cards with bidirectional links for roadmapped changes ([#1207](changelog/R1207.md))
- Forced multi-round refinement questionnaire ([#1206](changelog/R1206.md))
- Card labels with automatic kind and module labels ([#1205](changelog/R1205.md))

- Remove the HTML board frontend ([#1202](changelog/R1202.md))

### Fixed
- Fix: site Cookie-consent script uses unguarded Web Storage, so the notice can be neither shown nor dismissed when storage is blocked ([#1292](changelog/R1292.md))
- Fix: site The tampered-signature session test mutates the MAC to an identical value, so it fails nondeterministically (~1 in 16 runs) ([#1291](changelog/R1291.md))
- Fix: renderer Minimal BOARD.md golden fixture is stale after the Links column, so pristine render --check fails ([#1290](changelog/R1290.md))
- Fix: renderer Links column publishes follow-up ids of cards excluded from the view (private-card identifier leak) ([#1289](changelog/R1289.md))
- Fix: driver Questionnaire policy gate ignores rework cycles for cards refined before enforcement was enabled ([#1288](changelog/R1288.md))
- Fix: core Git artefact cache locator is dropped for sources with a subdir, so a healthy install verifies Missing ([#1287](changelog/R1287.md))
- Fix: cli `mdboard --actor <id> init` fails with a bare OS error before initialization ([#1286](changelog/R1286.md))
- Fix: cli `mdboard migrate` writes actors.toml outside the project when `[board] root` escapes the checkout ([#1285](changelog/R1285.md))
- Fix: cli `upstream merge` refuses while any batch is blocked, including archived batches ([#1284](changelog/R1284.md))
- Fix: cli `update-plan --to` accepts a non-version pin that silently disables the version guard ([#1283](changelog/R1283.md))
- Fix: cli CLI metadata writers follow repository symlinks and overwrite files outside the project ([#1282](changelog/R1282.md))
- Fix: cli `update --accept-migration` writes an empty guardian e-mail and exits 0 when the legacy owner has no e-mail ([#1281](changelog/R1281.md))
- Fix: actions The guardian/co-guardian office cannot veto or break a vote tie without the reviewer role ([#1280](changelog/R1280.md))
- Fix: actions Re-running `questionnaire enable` waives the mandatory refinement questionnaire for in-flight intent cards ([#1279](changelog/R1279.md))
- Fix: site Keycloak provisioning commands in the deployment README fail the required Compose interpolation ([#1241](changelog/R1241.md))
- Fix: site Site documentation and homepage still present the removed HTML board and HTTP API as current ([#1240](changelog/R1240.md))
- Fix: site Blockquote conversion leaves a fenced code block and a list item unrendered in the getting-started and estimation pages ([#1239](changelog/R1239.md))
- Fix: site Caddy access-log fields omit the client IP required by the fail2ban jail ([#1238](changelog/R1238.md))
- Fix: site OIDC callback, state/PKCE handling, userinfo-subject check and ES256 branch remain untested ([#1237](changelog/R1237.md))
- Fix: git merge_no_ff still trims non-NUL unmerged output, so a whitespace-only conflict name is dropped and the failure detail is empty ([#1236](changelog/R1236.md))
- Fix: driver Follow-up links are not written atomically; both intermediate states are unloadable and the driver has no rollback ([#1235](changelog/R1235.md))
- Fix: driver Questionnaire completion accepts an agent-recorded reduction, bypassing the mandatory minimum question count ([#1233](changelog/R1233.md))
- Fix: core Artefact lock verification traverses paths from the lockfile without containment checks ([#1232](changelog/R1232.md))
- Fix: core Module discovery silently drops a manifest when two ecosystems in one directory share a package name ([#1231](changelog/R1231.md))
- Fix: cli `init --no-prompt` still prompts for the upstream branch ([#1229](changelog/R1229.md))
- Fix: cli `mirror` drops public files under a nested board root ([#1228](changelog/R1228.md))
- Fix: cli `handover-prompt` and the rendered audit prompt still hard-code `.mdboard` ([#1227](changelog/R1227.md))
- Fix: cli `follow-up` and `questionnaire split` create cards without refreshing generated views ([#1226](changelog/R1226.md))
- Fix: cli Post-start auto-audit prompt offers only unreachable answers and fails `upstream start` after success ([#1225](changelog/R1225.md))
- Fix: cli `MDBOARD_AGENT_GIT_*` overrides the documented human author identity ([#1224](changelog/R1224.md))
- Fix: site Versioning page claims a CI `version check --fresh` gate that no workflow runs ([#1271](changelog/R1271.md))
- Fix: site Installer reports a PATH update it did not write, so a relocated install stays off PATH ([#1270](changelog/R1270.md))
- Fix: core Follow-up links are accepted on task cards even though no valid reciprocal link can exist for a task ([#1269](changelog/R1269.md))
- Fix: cli `mirror --snapshot --tag` fails when no Git identity is configured ([#1268](changelog/R1268.md))
- Fix: cli `rotation auto` hardcodes `--actor agent`, misattributing rotations and naming an unconfigured actor ([#1267](changelog/R1267.md))
- Fix: cli Read-only subcommands still fall through to the write branch policy ([#1266](changelog/R1266.md))
- Fix: cli Rotation mutations leave the generated ROTATIONS.md stale ([#1265](changelog/R1265.md))
- Fix: cli `upstream close` from a sandbox strands the version-metadata commit and bypasses the sandbox gate ([#1264](changelog/R1264.md))
- Fix: actions A failed visibility switch already removed the card's changelog entry ([#1263](changelog/R1263.md))
- Fix: actions An archived audit permanently blocks a new audit for the same module ([#1262](changelog/R1262.md))
- Fix: actions A batch cannot hand over when its only done task was archived ([#1261](changelog/R1261.md))
- Fix: actions A reworked intent re-pitches with the previous questionnaire agreement and cannot start a fresh questionnaire ([#1260](changelog/R1260.md))
- Fix: actions Questionnaire question counts accumulate across refinement cycles, so a later cycle passes the minimum with one new question ([#1259](changelog/R1259.md))
- Fix: actions A recorded commit value is passed to `git show` as an option, allowing arbitrary file writes ([#1258](changelog/R1258.md))
- Fix: driver Split follow-ups created directly in refine are never subject to the questionnaire or classification gate ([#1234](changelog/R1234.md))
- Fix: core Automatic labels are never reconciled with their derivation, so a promoted defect or a retitled audit keeps a reserved label that `mdboard check` rejects permanently ([#1230](changelog/R1230.md))
- Fix: cli Owner `upstream renew` reassigns the writer lease and locks the agent out for the rest of the iteration ([#1223](changelog/R1223.md))
- Fix: actions reopen-task can return an obsolete task to pending in a completed or canceled batch, stranding it with no legal path forward ([#1222](changelog/R1222.md))
- Fix: actions The archived freeze contract is not enforced by questionnaire_agree or split_card ([#1221](changelog/R1221.md))
- Fix: actions archive_card can archive a card with an open vote, leaving a vote that every vote action refuses to close ([#1220](changelog/R1220.md))
- Fix: actions Split and follow-up creation write two cards without rollback; a failure after the new card is written leaves a board that cannot load ([#1219](changelog/R1219.md))
- Fix: actions questionnaire_agree persists the classification label before the minimum-question guard, so a rejected agreement mutates the card without a journal entry ([#1218](changelog/R1218.md))
- Fix: actions Accepting or fast-tracking a defect leaves the kind-derived `bug` label on the resulting batch, so `mdboard check` fails with no sanctioned repair ([#1217](changelog/R1217.md))
- Fix: actions Split and follow-up intents are created public even when the source card is private, and the actions provide no visibility input ([#1216](changelog/R1216.md))
- Fix: cli Delegated `upstream merge` and `upstream release` accept owner authorisation but do not record the authoriser or statement ([#1055](changelog/R1055.md))

- Fix: cli `mdboard migrate` half-applies schema 3 and cannot resume the actor-role migration ([#1054](changelog/R1054.md))


## [0.2024.0] - 2026-12-08

### Fixed
- Fix: site Security alert log has no rotation or retention despite an intentionally noisy watcher ([#1201](changelog/R1201.md))
- Fix: site Sponsor dialog close button removes every visible focus indicator ([#1200](changelog/R1200.md))
- Fix: site Caddy access logs record session cookies, OIDC cookies and authorization codes ([#1199](changelog/R1199.md))
- Fix: site VitePress container directives render as literal `:::` text on six documentation pages ([#1198](changelog/R1198.md))
- Fix: serve Handover gate displays the previous review round after a changes-requested cycle ([#1197](changelog/R1197.md))
- Fix: serve Unauthenticated JSON endpoints disclose absolute filesystem paths and raw parser/OS error text ([#1196](changelog/R1196.md))
- Fix: driver Bare-id normalisation tests assert equality over empty fixture results ([#1195](changelog/R1195.md))
- Fix: driver Changelog validation rejects a changelog directory beside a multi-component board root ([#1194](changelog/R1194.md))
- Fix: driver Accepted-review gate trusts a stored round label, so a pre-handover legacy acceptance counts for the current round ([#1193](changelog/R1193.md))
- Fix: core Several policy configuration knobs are accepted and validated but never read ([#1192](changelog/R1192.md))
- Fix: core EffortEstimate accepts contradictory optimistic/realistic/pessimistic ordering ([#1191](changelog/R1191.md))
- Fix: core A manifest at the discovery/registry root gets an empty path instead of '.' ([#1190](changelog/R1190.md))
- Fix: core Rotation eligibility compares raw e-mail strings instead of canonical identities ([#1189](changelog/R1189.md))
- Fix: core Non-canonical seat_until dates pass validation and defeat the seat-expiry gate ([#1188](changelog/R1188.md))
- Fix: core Artefact manifests and overrides silently ignore unknown fields ([#1187](changelog/R1187.md))
- Fix: cli Read-only subcommands fall through to `BranchPolicy::Write`, so an agent is refused `order list`, `plugin list`, `stats`, `changelog check` and similar queries outside the upstream branch ([#1186](changelog/R1186.md))
- Fix: cli OWNER-001 builds owner-only paths with `format!`, so a board root with a trailing slash silently disables the `actors.toml`/`roadmap-override.md` protection ([#1185](changelog/R1185.md))
- Fix: cli `person add --seats/--until` without `--email` reports success and silently creates no stakeholder seat ([#1184](changelog/R1184.md))
- Fix: cli `migrate --yes` on an already schema-3 board commits an unrelated pending `mdboard.toml` edit as `migrate actor roles` ([#1183](changelog/R1183.md))
- Fix: cli `actor update --email` can silently orphan the guardian, leaving every governance command, including the repair commands, permanently refused ([#1182](changelog/R1182.md))
- Fix: cli `init` accepts an e-mail the guardian record rejects, exits 0 and leaves a board that no command can load ([#1181](changelog/R1181.md))
- Fix: cli Mirror secret scan drops keyword assignments that follow another word, so `export KEY=...` and `let api_key = ...` are published ([#1180](changelog/R1180.md))
- Fix: actions Non-transition actions persist a card before writing its journal event ([#1179](changelog/R1179.md))
- Fix: actions The runbook claims draft -> pitch, which the transition table forbids ([#1178](changelog/R1178.md))
- Fix: actions The require_override_reason policy is ignored ([#1177](changelog/R1177.md))
- Fix: actions set_no_code_reason accepts any active actor, including an observer ([#1176](changelog/R1176.md))
- Fix: actions The quality gate cannot run on audit or fix cards although pitch requires it ([#1175](changelog/R1175.md))
- Fix: actions The git commit attribution is not verified by any test ([#1174](changelog/R1174.md))
- Fix: actions An unreadable git repository wipes the recorded code commits ([#1173](changelog/R1173.md))
- Fix: actions Request-changes and unblock can create a second doing batch ([#1172](changelog/R1172.md))
- Fix: actions A refused private switch persists the card as private and leaves the public changelog entry ([#1171](changelog/R1171.md))
- Fix: actions A delegated veto can be executed by any active actor, including an observer ([#1170](changelog/R1170.md))
- Fix: actions Request-changes on an audit or fix card writes a task the board loader rejects ([#1169](changelog/R1169.md))
- Fix: site Three offering-catalogue sentences remain corrupted after the #1129 whitespace fix ([#1160](changelog/R1160.md))
- Fix: site Development env template omits /auth from OIDC_INTERNAL_ORIGIN, so the token exchange targets a 404 ([#1159](changelog/R1159.md))
- Fix: site OIDC ID-token and callback verification has no automated test ([#1158](changelog/R1158.md))
- Fix: site Backup restore drill never restores a stored backup and passes even when the restore fails ([#1157](changelog/R1157.md))
- Fix: serve Card detail pages inherit navigation state from the card title ([#1156](changelog/R1156.md))
- Fix: serve /api/schema.json omits the to_kind field of transitions ([#1155](changelog/R1155.md))
- Fix: serve Task dependencies in card JSON bypass visibility redaction and publish a private task id ([#1154](changelog/R1154.md))
- Fix: driver A changelog destination inside the board is accepted at load and only refused after it has been created ([#1153](changelog/R1153.md))
- Fix: core Git-sourced artefacts are recorded without a verifiable path and always report Missing ([#1152](changelog/R1152.md))
- Fix: core Event validation rejects the fast-track journal pair, so fast-track fails after mutating the card ([#1151](changelog/R1151.md))
- Fix: cli build.rs does not rerun when Git HEAD changes, so the embedded COMMIT can be stale ([#1150](changelog/R1150.md))
- Fix: cli Rotation events record executor "agent" for rotations executed by humans ([#1149](changelog/R1149.md))
- Fix: cli Board-state paths are hardcoded to .mdboard and ignore the configured [board] root ([#1148](changelog/R1148.md))
- Fix: cli upstream close hardcodes --actor agent and cannot close iterations on boards with a differently named agent ([#1147](changelog/R1147.md))
- Fix: cli Guardian co-add and transfer persist an invalid mdboard.toml with no rollback ([#1146](changelog/R1146.md))
- Fix: actions action_authority disagrees with transition for Cancel, Recover and Unblock ([#1145](changelog/R1145.md))
- Fix: actions resolve_vote closes an unresolved vote and prevents the required guardian tie-break ([#1144](changelog/R1144.md))
- Fix: actions Failed actions leave partially applied state because late side effects are not rolled back ([#1143](changelog/R1143.md))
- Fix: actions Read-only observers can write decisions, questions, reviews and commit provenance ([#1142](changelog/R1142.md))
- Fix: actions Archive freeze is not enforced by fast-track, the vote lifecycle or commit/no-code writes ([#1141](changelog/R1141.md))
- Fix: actions fast_track always fails after persisting the card as a roadmap batch ([#1140](changelog/R1140.md))
- Fix: actions Defect and Research intents bypass the stakeholder vote gate ([#1139](changelog/R1139.md))
- Fix: site Caddy access-log retention is not bounded by age despite the seven-day privacy policy ([#1130](changelog/R1130.md))
- Fix: site Four offering texts are corrupted by the price-removal edit ([#1129](changelog/R1129.md))
- Fix: site Public Keycloak login has no brute-force protection or request rate limit ([#1128](changelog/R1128.md))
- Fix: site A failed pg_dump leaves a valid empty backup file that retention can keep ([#1127](changelog/R1127.md))
- Fix: site Docker image build cannot read the process-model source outside its build context ([#1126](changelog/R1126.md))
- Fix: serve BuildOutput.findings is hard-coded to zero and reported as a metric ([#1125](changelog/R1125.md))
- Fix: serve Published site build tree and symlink escape the generated-output conventions ([#1124](changelog/R1124.md))
- Fix: driver `append_changelog` matches a category heading by substring, so a qualified heading such as `### Added (experimental)` is split and its qualifier is merged into the new bullet ([#1123](changelog/R1123.md))
- Fix: driver `append_changelog` creates the changelog entry and directory before refusing a symlinked `CHANGELOG.md`, leaving a stray entry on a failed completion ([#1122](changelog/R1122.md))
- Fix: driver Loaded artifact paths are not retained: a non-lowercase `.md` extension is accepted by `load` but writers and the round repair address `<id>.md`, so an update creates a duplicate id on case-sensitive filesystems ([#1121](changelog/R1121.md))
- Fix: core Event validation accepts state-transition events without a card and unblock events that return to arbitrary states ([#1120](changelog/R1120.md))
- Fix: core Vote::validate accepts passed or rejected outcomes while seats are missing from the ballot record ([#1119](changelog/R1119.md))
- Fix: core The #1067 meeting fix makes the documented `meeting dismiss` path fail for any meeting with an open question ([#1118](changelog/R1118.md))
- Fix: cli Interactive `init` writes a reviewer actor id unquoted into the TOML table header ([#1117](changelog/R1117.md))
- Fix: cli Lifecycle gates record an arbitrary `--authorised-by` when the executing actor is already a maintainer ([#1116](changelog/R1116.md))
- Fix: cli `person add --guardian` accepts an agent actor and locks out all governance commands ([#1115](changelog/R1115.md))
- Fix: cli Branch policy classifies `push` as a write command, so a delegated agent can never publish nightly ([#1114](changelog/R1114.md))
- Fix: cli Mirror keep_public preservation follows symlinks in the public target and can publish host files ([#1113](changelog/R1113.md))
- Fix: cli `mdboard person git` writes an actors.toml that `Actors::load` rejects and reports success ([#1112](changelog/R1112.md))
- Fix: actions Archived cards are frozen only for state transitions: edit_card and estimate still mutate them ([#1111](changelog/R1111.md))
- Fix: actions Board writes bypass the driver's containment helper: set_visibility rewrites CHANGELOG.md through a symlink and writes outside the repository ([#1110](changelog/R1110.md))
- Fix: actions Archiving a pending task hides it from views but still blocks batch handover ([#1109](changelog/R1109.md))
- Fix: actions The read-only observer role can refine, edit, create and cancel cards: Authority::Human is not mapped to the human capability ladder ([#1108](changelog/R1108.md))
- Fix: site Search dialog has an unlabelled input, invalid listbox semantics and no focus trap ([#1090](changelog/R1090.md))
- Fix: site Windows install story is contradictory: two public pages advertise it while the full install guide says Windows is untested, and the nightly PowerShell failure does not explain the nightly/Rust requirement ([#1089](changelog/R1089.md))
- Fix: site Operator deployment README sends customers to /portal/sign-in, which the module never builds and the privacy policy says does not exist ([#1088](changelog/R1088.md))
- Fix: site The normative process-model link in /docs/process targets a non-existent main-branch path and returns 404 ([#1087](changelog/R1087.md))
- Fix: site 404 page emits canonical and og:url pointing at https://mdboard.io/404/, a URL that returns 404 ([#1086](changelog/R1086.md))
- Fix: site No automated tests cover the security-relevant rate limiter, OIDC/session code or installer; CI only builds and greps static output ([#1085](changelog/R1085.md))
- Fix: site Dynamic content routes expose raw content ids or a shared "Offerings" title in document and social metadata ([#1084](changelog/R1084.md))
- Fix: serve Archived cards remain visible through parent task lists and meeting links ([#1083](changelog/R1083.md))
- Fix: serve An empty visible estimate set renders as negative zero (€-0.0000 / -0.0) ([#1082](changelog/R1082.md))
- Fix: serve Standing-order scopes publish private card identifiers in the public JSON API ([#1081](changelog/R1081.md))
- Fix: serve Private active batch's vote is published on the unauthenticated board page ([#1080](changelog/R1080.md))
- Fix: git create_branch resolves the start point as an ambiguous short revision, so a same-named tag breaks or redirects it ([#1079](changelog/R1079.md))
- Fix: git ensure_no_conflicts trims git diff --name-only output, so a whitespace-only conflicted path bypasses the guard ([#1078](changelog/R1078.md))
- Fix: git Commit helpers create a commit inside a rebase or git am whenever the index has changes ([#1077](changelog/R1077.md))
- Fix: git stage_all resolves unmerged paths before the conflict guard, so the documented mdboard commit path still commits conflict markers ([#1076](changelog/R1076.md))
- Fix: driver Review-round repair rewrites line endings and delimiter whitespace, not only round and migration_note ([#1075](changelog/R1075.md))
- Fix: driver ID allocators saturate to an existing id at the numeric maximum ([#1074](changelog/R1074.md))
- Fix: driver Orders load under any filename but are written as <id>.md, so a renamed order makes the board unloadable ([#1073](changelog/R1073.md))
- Fix: driver Legacy-handover fallback mixes whole-second at with nanosecond review ids and can move a review into the next round ([#1072](changelog/R1072.md))
- Fix: driver Load follows symlinked artefact entries and rotations.toml outside the board ([#1071](changelog/R1071.md))
- Fix: core A PERT overflow makes the weighted consistency check vacuous ([#1069](changelog/R1069.md))
- Fix: core Nested CodeCommit and AgentInfo silently accept and drop unknown fields ([#1068](changelog/R1068.md))
- Fix: core An accepted or dismissed meeting may still have unresolved questions ([#1067](changelog/R1067.md))
- Fix: core An agent-default decision may carry a human authorisation statement ([#1066](changelog/R1066.md))
- Fix: core Event validation accepts impossible state transitions and arbitrary actions ([#1065](changelog/R1065.md))
- Fix: core Vote validation double-counts expired seats and accepts contradicting outcomes ([#1064](changelog/R1064.md))
- Fix: core Actor registry accepts duplicate e-mails, so a contributor can hold the guardian office ([#1063](changelog/R1063.md))
- Fix: cli `init` emits template strings with Rust `Debug` escaping, producing invalid TOML for control characters ([#1062](changelog/R1062.md))
- Fix: cli `mirror --tag` without snapshot silently creates no tag but records the tag in the receipt ([#1061](changelog/R1061.md))
- Fix: cli Delegated `upstream close` passes the owner-or-delegated gate but always fails in the owner-only close-iteration step ([#1060](changelog/R1060.md))
- Fix: cli `upstream close` bumps the version before checking that an iteration is open, so a rerun commits a second minor bump ([#1059](changelog/R1059.md))
- Fix: cli `actor update --display-name ""` reports success but writes an actor registry that `Actors::load` rejects ([#1058](changelog/R1058.md))
- Fix: cli `audit fixes` counts Low-confidence findings that it skips against the fix-card cap ([#1057](changelog/R1057.md))
- Fix: actions create_fix idempotency keys on an optional Finding: body line, so id-less findings collapse onto one card and bodies without the line still duplicate ([#1053](changelog/R1053.md))
- Fix: actions Archive does not freeze a card: archived cards remain transitionable and are excluded from roadmap/WIP views and counts, allowing hidden committed work and a roadmap-limit bypass ([#1052](changelog/R1052.md))
- Fix: actions A delegated tie-break needs no authorisation statement and leaves no guardian identity in the vote, so any human can break a tie in the guardian's name ([#1051](changelog/R1051.md))
- Fix: cli Delegated `upstream merge` and `upstream release` accept owner authorisation but do not record the authoriser or statement ([#1092](changelog/R1092.md))
- Fix: cli `mdboard migrate` half-applies schema 3 and cannot resume the actor-role migration ([#1091](changelog/R1091.md))
- Fix: driver append_changelog follows a symlinked CHANGELOG.md and copies an outside file into the repository ([#1070](changelog/R1070.md))
- Fix: cli Generated BOARD.md/ROADMAP.md expose public tasks of private batches and pending meetings linked to private cards ([#1056](changelog/R1056.md))
- Fix: actions fast_track still ignores a failed quality gate, so pass -> fail -> fast-track bypasses the gate that #1010 fixed for pitch ([#1050](changelog/R1050.md))
- Fix: site Caddy redirects /reference to /reference/cli, a path the site never builds ([#1041](changelog/R1041.md))
- Fix: site Installer PATH setup silently does nothing when the shell rc file does not exist ([#1040](changelog/R1040.md))
- Fix: site Advertised nightly install command always builds from source and fails without a Rust toolchain ([#1039](changelog/R1039.md))
- Fix: site Login rate limit is keyed on a client-controlled X-Forwarded-For value, so it is spoofable or global depending on configuration ([#1038](changelog/R1038.md))
- Fix: site Every page shares one meta description and the document head has no canonical or social image ([#1037](changelog/R1037.md))
- Fix: serve Archived public cards are served by the card API but absent from the published site ([#1036](changelog/R1036.md))
- Fix: serve Read-only and watch builds still render live meeting action controls ([#1035](changelog/R1035.md))
- Fix: serve Roadmap counts, cost totals and handover task tallies still include private cards ([#1034](changelog/R1034.md))
- Fix: serve Private card identifiers leak through meetings surfaces ([#1033](changelog/R1033.md))
- Fix: git create_branch passes unguarded positional arguments to `git branch`, so option-like names are executed as options and can reset an existing branch ([#1032](changelog/R1032.md))
- Fix: git Commit helpers commit unresolved conflict markers because no unmerged-index guard exists before staging ([#1031](changelog/R1031.md))
- Fix: git Commit helpers create an empty commit inside an in-progress rebase because every `operation_in_progress` result is treated as a concluding operation ([#1030](changelog/R1030.md))
- Fix: driver pending_cleanup_prompt orders RFC 3339 timestamps as strings ([#1029](changelog/R1029.md))
- Fix: driver Artefact files are loaded under any name but writers and the round repair address them by id ([#1028](changelog/R1028.md))
- Fix: driver write_text deletes a pre-existing file when the temporary name collides ([#1027](changelog/R1027.md))
- Fix: driver append_changelog mutates the changelog directory before containment and only checks the project root ([#1026](changelog/R1026.md))
- Fix: driver Review-round repair silently mis-derives rounds when a handover event id has no nanosecond prefix ([#1025](changelog/R1025.md))
- Fix: driver Load reads board content through symlinked collection directories outside the project ([#1024](changelog/R1024.md))
- Fix: core A forced review is accepted without the recorded reason the review contract requires ([#1023](changelog/R1023.md))
- Fix: core Decision questionnaires accept duplicate alternatives as two distinct choices ([#1022](changelog/R1022.md))
- Fix: core Vote validation accepts Passed outcomes the resolver cannot produce and never checks rejected outcomes ([#1021](changelog/R1021.md))
- Fix: core Discovery silently drops a second supported manifest in the same directory ([#1020](changelog/R1020.md))
- Fix: core canonical_email accepts malformed addresses with internal whitespace or extra @, so the duplicate-seat guard is bypassable ([#1019](changelog/R1019.md))
- Fix: cli `init --subscription` double-escapes quotes and backslashes in mdboard.toml ([#1018](changelog/R1018.md))
- Fix: cli `audit fixes` trusts the findings file: no audit-id, schema or confidence validation ([#1017](changelog/R1017.md))
- Fix: cli `mdboard audit prompt` rejects the documented invocation after printing the prompt ([#1016](changelog/R1016.md))
- Fix: cli `mdboard migrate` commits actor-role changes and then aborts on a schema-2 board ([#1015](changelog/R1015.md))
- Fix: cli `mdboard migrate` leaves legacy `roles` in actors.toml and the migrated board becomes unloadable ([#1014](changelog/R1014.md))
- Fix: cli `mdboard push` pushes the branch and then always fails at the mirror stage ([#1013](changelog/R1013.md))
- Fix: actions record_vote accepts the system-only Expired choice, letting a caller manufacture the all-seats-expired automatic pass ([#1012](changelog/R1012.md))
- Fix: actions create_fix is not idempotent, so re-running audit fixes or retrying audit execute duplicates fix cards until the cap is exhausted ([#1011](changelog/R1011.md))
- Fix: actions The quality-gate freshness check uses the last successful gate and ignores a later failed gate, so a failed re-run does not block pitch or fast-track ([#1010](changelog/R1010.md))
- Fix: actions Vote resolution accepts a tie-break from any human and records it as a guardian tie-break ([#1009](changelog/R1009.md))

- Fix: actions A failing handover-meeting close runs after the card, event and changelog are persisted, leaving the transition committed but reported as failed ([#1008](changelog/R1008.md))

### Added

- Feature: prompt the agent to clean temporary build artefacts at iteration close ([#0999](changelog/R0999.md))


## [0.2023.0] - 2026-12-07

### Added
- Fix: cli update --accept-migration rewrites every card unconditionally ([#0993](changelog/R0993.md))
- CI fails on Rust 1.88 clippy and git committer identity ([#0998](changelog/R0998.md))

- Audit cards are written into CHANGELOG.md ([#0991](changelog/R0991.md))

### Fixed
- Fix: cli No supported migration for legacy per-artifact review rounds ([#0992](changelog/R0992.md))
- Fix: site Version endpoints re-attempt a failing upstream on every request with no negative cache or rate limit ([#0990](changelog/R0990.md))
- Fix: site Cookie notice and policy omit the preview acknowledgement and OIDC state cookies ([#0989](changelog/R0989.md))
- Fix: site Docker install instructions use image tags the release process never publishes ([#0988](changelog/R0988.md))
- Fix: site Legal index, accessibility statement, disclaimer and sponsor/why pages have no navigation entry point ([#0987](changelog/R0987.md))
- Fix: serve Read-only and watch builds advertise write and sign-in affordances that cannot work ([#0985](changelog/R0985.md))
- Fix: serve Web review provenance records the batch creator as authored_by ([#0984](changelog/R0984.md))
- Fix: serve Generated Markdown views and static pages still expose private cards and private-parent children ([#0983](changelog/R0983.md))
- Fix: serve Card detail JSON and pages disclose private child tasks ([#0982](changelog/R0982.md))
- Fix: renderer Unicode Cf filtering is incomplete after the #0807 fix: more format controls reach BOARD.md and ROADMAP.md ([#0981](changelog/R0981.md))
- Fix: git Merge and cherry-pick state is still not concluded by the commit helpers, and `is_clean` now covers only `MERGE_HEAD` ([#0980](changelog/R0980.md))
- Fix: git `parse_status_z` mishandles worktree-column renames, returning corrupted paths and hiding owner-only changes ([#0979](changelog/R0979.md))
- Fix: git `tag_exists` still reports every Git failure as `Ok(false)` and leaks stderr ([#0978](changelog/R0978.md))
- Fix: git Ambiguous short ref names corrupt branch identity across `current_branch`, `branches()` and `merge_no_ff`, and let `mdboard init` reset an existing lifecycle branch ([#0977](changelog/R0977.md))
- Fix: driver The changelog directory guard is bypassable with a ./ prefix ([#0976](changelog/R0976.md))
- Fix: driver Board writers create directories before checking containment ([#0975](changelog/R0975.md))
- Fix: driver Bare card IDs are still compared literally by two query APIs ([#0974](changelog/R0974.md))
- Fix: driver Overflow fix is incomplete: four allocators still use unchecked + 1 ([#0973](changelog/R0973.md))
- Fix: driver Four-eyes acceptance trusts four_eyes/forced from the review artefact ([#0972](changelog/R0972.md))
- Fix: driver Board-root and non-card writer containment is still unenforced ([#0971](changelog/R0971.md))
- Fix: core Single-module discovery strips the module's own qualifier as if it were a shared prefix ([#0970](changelog/R0970.md))
- Fix: core Manifest version validation is still not semver and now rejects valid pre-release/build versions ([#0969](changelog/R0969.md))
- Fix: core Stakeholder and ballot e-mail identity is not canonicalized, so one person can hold two counted seat identities ([#0968](changelog/R0968.md))
- Fix: cli `plugin verify <unknown-name>` exits successfully ([#0967](changelog/R0967.md))
- Fix: cli `init --init-git` never creates nightly/stable after the first commit; release is blocked ([#0966](changelog/R0966.md))
- Fix: cli `mdboard push` fabricates owner authorisation and forces mirror safety gates ([#0965](changelog/R0965.md))
- Fix: cli Rotation next/set mutate rotations.toml before actor validation ([#0964](changelog/R0964.md))
- Fix: cli `plugin lock` accepts a retired maintainer ([#0963](changelog/R0963.md))
- Fix: cli `version prepare-build` cannot bootstrap a board without BUILD ([#0962](changelog/R0962.md))
- Fix: cli `changelog backfill --apply` fails when the changelog directory is absent ([#0961](changelog/R0961.md))
- Fix: actions Six tests cover 47 public functions; vote, review, meeting, SSH and order paths remain untested ([#0959](changelog/R0959.md))
- Fix: actions Roadmap SSH gate accepts any historical verification and fast_track shares the stale check ([#0958](changelog/R0958.md))
- Fix: actions A delegated veto discards the guardian's authorisation statement and accepts an unaudited veto_by ([#0957](changelog/R0957.md))
- Fix: actions Vote lifecycle authority is inconsistent with the documented agent-run flow and CLI help ([#0956](changelog/R0956.md))
- Fix: actions Automatic handover close still accepts meetings with unresolved questions and closed meetings remain mutable ([#0955](changelog/R0955.md))
- Fix: actions Review still accepts a non-human authored_by and agent transcription with no recorded human authorisation ([#0954](changelog/R0954.md))
- Fix: actions Review rounds are forced per artifact and later accepted reviews mask earlier changes-required reviews ([#0953](changelog/R0953.md))
- Fix: site Advertised `curl ... | sh` installer requires bash and aborts on Debian/Ubuntu ([#0986](changelog/R0986.md))
- Fix: cli Guardian transfer and co-add accept private keys despite the ssh-add guard ([#0960](changelog/R0960.md))
- Fix: actions Passed votes are rejected by Vote::validate for capped quorum, abstentions, tie-breaks and automatic approval ([#0952](changelog/R0952.md))



## [0.2022.0] - 2026-12-05

### Added

- First-class local artefacts under plugins/mdboard/<id-path> ([#0757](changelog/R0757.md))

### Fixed
- Fix: site Deployment instructions use .env.production, which Compose never loads ([#0435](changelog/R0435.md))
- Fix: cli Stale v1 owner role checks block owner iteration start, lease renewal and plugin lock ([#0393](changelog/R0393.md))
- Fix: actions Decision events accept fabricated or invalid human authorisers ([#0387](changelog/R0387.md))
- Fix: actions Vote veto accepts a named guardian without consent or recorded authorisation ([#0386](changelog/R0386.md))
- Fix: cli Commit identity/path rules are enforced only when --identity is explicit ([#0395](changelog/R0395.md))
- Fix: actions Vote resolution and tie-break bypass guardian authority ([#0385](changelog/R0385.md))
- Fix: driver Artefact IDs and card IDs are used as filename components without confinement ([#0408](changelog/R0408.md))
- Fix: cli Fresh board owner has no e-mail, so guardian recognition and every governance command fail ([#0394](changelog/R0394.md))
- Fix: git Non-UTF-8 path aborts dirty_paths and silently disables the OWNER-001 check ([#0416](changelog/R0416.md))
- Fix: site Database dumps are written world-readable and unencrypted ([#0442](changelog/R0442.md))
- Fix: serve An agent session can attribute an accepted review to an arbitrary human and erase the transcription record ([#0427](changelog/R0427.md))
- Fix: site Docker-exec security watcher has no systemd unit ([#0437](changelog/R0437.md))
- Fix: core Git artefact cache key is not injective, so installing one artefact can delete another artefact's cache ([#0403](changelog/R0403.md))
- Fix: renderer Incomplete Markdown escaping corrupts table rows for newline and backslash-pipe titles ([#0423](changelog/R0423.md))
- Fix: git merge_no_ff labels every failure a conflict, drops the cause, and ignores abort failure ([#0417](changelog/R0417.md))
- Fix: core A Fix dependency is checked only for count, not for being a card/audit id ([#0407](changelog/R0407.md))

- Fix: serve The handover review form pre-fills identities that the review endpoint always rejects ([#0433](changelog/R0433.md))


## [0.2021.0] - 2026-12-05

### Fixed
- Fix: core Audit and fix cards bypass the estimate requirement ([#0148](changelog/R0148.md))
- Fix: actions Veto is not restricted to guardian/co-guardian and records the executor ([#0178](changelog/R0178.md))
- Fix: actions Quality-gate evidence is not scoped to the current pitch attempt ([#0179](changelog/R0179.md))
- Fix: driver Roadmap count excludes audit and fix cards ([#0149](changelog/R0149.md))
- Fix: renderer BOARD.md Active section drops audit and fix batches ([#0289](changelog/R0289.md))
- Fix: actions Private visibility change leaves CHANGELOG entry for custom changelog directory ([#0176](changelog/R0176.md))
- Fix: actions Meeting gates are unauthenticated and leave no event-journal record ([#0255](changelog/R0255.md))
- Fix: actions Observer and contributor roles can execute maintainer-gated transitions and mutate cards ([#0321](changelog/R0321.md))
- Fix: git Path helpers return display strings, so owner-only and commit-class checks can be bypassed ([#0350](changelog/R0350.md))
- Fix: serve Roadmap page count and rows disagree for audit/fix cards ([#0156](changelog/R0156.md))
- Fix: serve A committed transition is reported as HTTP 500 when the following site rebuild fails ([#0296](changelog/R0296.md))
- Fix: driver Artifact ids are interpolated into write paths without path validation, allowing writes outside .mdboard ([#0200](changelog/R0200.md))
- Fix: core Fix cards can exist without an audit dependency ([#0147](changelog/R0147.md))
- Fix: serve The served site is deleted and rewritten in place, so rebuilds expose 404s and can overlap ([#0297](changelog/R0297.md))
- Fix: driver append_changelog inserts new bullets into an already released section ([#0201](changelog/R0201.md))
- Fix: cli auto-audit plan creates cards without explicit approval ([#0143](changelog/R0143.md))
- Fix: serve Any authenticated actor can record a human batch review under another human's name ([#0361](changelog/R0361.md))
- Fix: serve Concurrent write requests are not serialized, so state-transition guards can be applied more than once ([#0221](changelog/R0221.md))
- Fix: actions Vote resolution and tie-break have no authority check ([#0177](changelog/R0177.md))
- Fix: renderer BOARD.md Active section drops audit and fix batches ([#0215](changelog/R0215.md))
- Fix: actions Fix cards cannot reach completion: Batch-only estimate and task gates block Kind::Fix ([#0254](changelog/R0254.md))
- Fix: actions Maintainer cannot review because the reviewer capability uses exact role equality ([#0320](changelog/R0320.md))
- Fix: renderer BOARD.md active section excludes audit and fix cards ([#0153](changelog/R0153.md))
- Fix: cli Release tag and notes use the mdboard tool version, not the project VERSION ([#0183](changelog/R0183.md))
- Fix: site pg Pool has no error listener, so an idle connection error becomes an uncaught exception ([#0303](changelog/R0303.md))
- Fix: cli Audit report attachment is allowed before audit execution ([#0144](changelog/R0144.md))
- Fix: renderer Roadmap accounting diverges between renderer and driver ([#0154](changelog/R0154.md))
- Fix: driver `four_eyes = false` self-review can be recorded but never satisfies completion ([#0342](changelog/R0342.md))
- Fix: serve A committed action is reported as HTTP 500 when the subsequent site rebuild fails ([#0222](changelog/R0222.md))
- Fix: actions Audit cards bypass draft, refine and pitch events ([#0140](changelog/R0140.md))
- Fix: renderer BOARD.md Active omits audit and fix cards in active batch states ([#0356](changelog/R0356.md))
- Fix: serve Site builds are not serialized or atomic, so concurrent rebuilds fail and the site is transiently missing or partial ([#0223](changelog/R0223.md))
- Fix: actions Fix cards can be created before audit execution evidence ([#0141](changelog/R0141.md))
- Fix: renderer Renderer has no automated tests; the documented fixture gate is stale and fails ([#0357](changelog/R0357.md))
- Fix: actions Quality-gate override fabricates owner authorisation and bypasses human authorisation ([#0175](changelog/R0175.md))
- Fix: git Non-NUL path parsing loses rename sources and quoted paths, enabling governance-check bypass ([#0207](changelog/R0207.md))
- Fix: git Renamed owner-only files bypass OWNER-001 ([#0151](changelog/R0151.md))
- Fix: cli Privileged governance changes are authorised by a hard-coded `owner` string and record nothing ([#0262](changelog/R0262.md))
- Fix: core Artefact ID is used as a filesystem path, allowing cache-root escape on Windows ([#0336](changelog/R0336.md))
- Fix: serve Concurrent mutating requests are not serialized, so one guarded transition can be committed many times ([#0295](changelog/R0295.md))
- Fix: driver Artifact IDs are used as filename components without confinement ([#0343](changelog/R0343.md))
- Fix: driver Solo mode owner self-review is never accepted, so handover completion is blocked ([#0199](changelog/R0199.md))
- Fix: cli `push` exits successfully when the public mirror fails ([#0329](changelog/R0329.md))
- Fix: site Backups omit the Keycloak database and the restore test queries a removed table ([#0369](changelog/R0369.md))

- Fix: cli `upstream close` synthesises an `owner` authorisation and drops it from the merge event ([#0328](changelog/R0328.md))


## [0.2019.0] - 2026-12-01


## [0.2018.0] - 2026-12-01


## [0.2017.0] - 2026-12-01

### Fixed



## [0.2016.0] - 2026-11-28


## [0.2015.0] - 2026-11-28

### Changed

- Improve generated changelog structure and public report content ([#0165](changelog/R0165.md))


## [0.2014.0] - 2026-11-28


## [0.2013.0] - 2026-11-28

### Added
- Replace owner/member model with human roles and governance offices ([#0311](changelog/R0311.md))
- Business telephone number for Accamoto imprint ([#0238](changelog/R0238.md))
- Run auto-audit prompt after opening a new iteration ([#0245](changelog/R0245.md))
- Align public legal pages with Accamoto operator and remove Paddle/newsletter ([#0242](changelog/R0242.md))
- Relicense mdBoard under Apache-2.0 ([#0237](changelog/R0237.md))
- Upstream close cannot commit Cargo.lock metadata ([#0166](changelog/R0166.md))
- Human-instructed iteration close and open ([#0161](changelog/R0161.md))
- Human-instructed upstream push to remote ([#0164](changelog/R0164.md))
- Record card code-change commit hashes after review acceptance ([#0163](changelog/R0163.md))
- Embed public changelog and summarise project updates ([#0162](changelog/R0162.md))
- Legacy git identity fields block person git migration ([#0139](changelog/R0139.md))
- Configurable post-iteration auto-audit programme ([#0130](changelog/R0130.md))
- Actor Git identity cannot be updated and duplicate singular fields exist ([#0129](changelog/R0129.md))
- CI clippy fails on nightly: nonminimal_bool in decision authorization check ([#0128](changelog/R0128.md))
- Retire VitePress and make the Astro site the single documentation source ([#0126](changelog/R0126.md))
- Owner decision questionnaires and recursive refinement dialogue ([#0125](changelog/R0125.md))
- Agent awareness and owner journey for artefacts by audience ([#0122](changelog/R0122.md))
- Owner-local overrides for installed artefacts, audience and style ([#0121](changelog/R0121.md))
- Artefact anatomy: prompts, reference, presentation and templates ([#0120](changelog/R0120.md))
- Artefact documentation, catalogue guide and migration ([#0119](changelog/R0119.md))
- Artefact security, licensing, trust and publication ([#0118](changelog/R0118.md))
- Artefact CLI, configuration, authoring and lifecycle ([#0117](changelog/R0117.md))
- Artefact freshness, presentation drift and handover gate ([#0116](changelog/R0116.md))
- Agent artefact discovery, audience-aware suggestions and coverage gaps ([#0115](changelog/R0115.md))
- Artefact registry, catalogue taxonomy and bootstrap set ([#0114](changelog/R0114.md))
- Artefact provisioning: local templates, remote Git sources, packs and presets ([#0113](changelog/R0113.md))
- Artefact model, metadata, audience and catalogue dimensions ([#0112](changelog/R0112.md))
- Roadmap-wide implementation with one aggregate handover ([#0111](changelog/R0111.md))
- Built-in thank-you to agents ([#0110](changelog/R0110.md))
- Roadmap implementation is one ongoing goal until handover ([#0109](changelog/R0109.md))
- Solo-owner fast-track to roadmap without pitch ([#0108](changelog/R0108.md))
- Allow sole-owner handover review without role switching ([#0107](changelog/R0107.md))
- Init cannot create missing upstream, nightly or stable branches ([#0105](changelog/R0105.md))
- Delegated iteration close, push, mirror and release ([#0098](changelog/R0098.md))
- Context may report wrong active batch ([#0102](changelog/R0102.md))
- Stale second edit silently overwrites first edit ([#0101](changelog/R0101.md))
- edit body-file accepts YAML frontmatter ([#0100](changelog/R0100.md))
- Integrate public mirror publishing into mdBoard ([#0104](changelog/R0104.md))
- Snapshot public mirror history per release ([#0061](changelog/R0061.md))
- Repository and website contradict AGPLv3-only public licence ([#0091](changelog/R0091.md))
- Three-identity commit management: human, agent, mdboard ([#0092](changelog/R0092.md))
- Docker tag naming scheme ([#0097](changelog/R0097.md))
- Force agent implementation onto upstream ([#0096](changelog/R0096.md))
- Allow editing card title and body in draft and refine ([#0095](changelog/R0095.md))
- Built-in versioning and lifecycle-aware version rules (reconciled) ([#0094](changelog/R0094.md))

- Move changelog details to public root ([#0057](changelog/R0057.md))



## 2026-10-25

- Adopt mdBoard for this repository ([#0001 report](changelog/R0001.md))
- Create card-scoped attachment storage ([#0003 report](changelog/R0003.md))
- Design the mdBoard HTML board renderer ([#0002 report](changelog/R0002.md))
- Rename process to .mdboard ([#0005 report](changelog/R0005.md))
- Hint users to adapt cost estimates after init ([#0004 report](changelog/R0004.md))

## 2026-10-28

- Add stakeholders and stakeholder-board voting ([#0006 report](changelog/R0006.md))
- Add persistent standing orders for the sidekick ([#0007 report](changelog/R0007.md))

## 2026-10-29

- Integrate the VitePress web documentation into `web/mdboard-io`.

- Add guardian and co-guardian SSH authentication ([#0012 report](changelog/R0012.md))
- Prevent ad-hoc .mdboard directory creation ([#0014 report](changelog/R0014.md))
- Add private-to-public mirror command ([#0025 report](changelog/R0025.md))
- Define proposal, defect, research, batch and task kinds ([#0008 report](changelog/R0008.md))
- Rename sidekick to agent ([#0009 report](changelog/R0009.md))
- Summarize migrations as a net version jump ([#0010 report](changelog/R0010.md))
- Rename cycle to iteration ([#0011 report](changelog/R0011.md))
- Audit landing page value proposition ([#0023 report](changelog/R0023.md))
- Execute a started batch as an ongoing agent goal ([#0026 report](changelog/R0026.md))
- Add a soft quality gate before pitch ([#0027 report](changelog/R0027.md))
- Integrate VitePress docs into the repository ([#0028 report](changelog/R0028.md))
- Add rotating responsibility tokens ([#0029 report](changelog/R0029.md))
- Archive cards instead of deleting them ([#0030 report](changelog/R0030.md))
- Add a sandbox branch mode ([#0031 report](changelog/R0031.md))

## 2026-11-02

- Graceful context-exhaustion handover ([#0032 report](changelog/R0032.md))
- Add obsolete task state ([#0033 report](changelog/R0033.md))
- Add mdboard update command ([#0036 report](changelog/R0036.md))
- Add CLI people management ([#0034 report](changelog/R0034.md))
- Agent Git commit identity ([#0035 report](changelog/R0035.md))
- Task obsolete action rejected ([#0038 report](changelog/R0038.md))
- Obsolete task parent/dependency guards ([#0039 report](changelog/R0039.md))
- Require doing parent for task obsolete ([#0040 report](changelog/R0040.md))

## 2026-11-04


## 2026-11-10

- Rewrite VitePress site as Node.js application ([#0056 report](changelog/R0056.md))
- Web container receives production admin and payment secrets ([#0074 report](changelog/R0074.md))
- Disclaimer falsely states that mdBoard is Apache-2.0 ([#0078 report](changelog/R0078.md))
- Net prices are shown without consumer gross-price treatment ([#0079 report](changelog/R0079.md))
- Accessibility and BFSG statement is an unpublished draft ([#0081 report](changelog/R0081.md))

## 2026-11-14

- Private cards excluded from public changelog ([#0058 report](changelog/R0058.md))

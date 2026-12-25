# Defects of the old version, looked for in the new one

A hundred defects that the old version (Rust server and desktop app, TypeScript web client) had and repaired. For each one: would the new version, written in Blood, have it, and would its tests have found it? The table is [old-defects.tsv](old-defects.tsv), one line per defect. Looked at on 24 and 25 December 2026.

Every row was judged against the same state of the new version, commit `b11eab465` of 24 December 2026, 22:56. Others repaired things at the same time, so a defect that is `there` in the table may have been repaired by somebody else before this page landed. The tests that prove a row are those of the state with the repairs of this comparison.

## How the sample was drawn

The rule was written down before the first commit was read. `python3 tools/old-defects.py` draws the same hundred each time.

1. All commits of v0.34 without merges whose subject starts with "fix", oldest first, each subject once: 497.
2. 143 were left out by subject and changed files: 83 about build, release and operation, 29 that change only tests, 3 that change only texts, and 28 about parts that the new version does not have (Postgres, Redis, mediasoup, libwebrtc and others). Those 28 cannot come back as they were. What does the same work now can have defects of its own, and this sample says nothing about them.
3. Of the 354 left, every 3.54th by date.
4. Seven drawn commits belonged to a class of step 2 after all when read. The next one by date took their place. They are listed with the reason in the script.

A commit that repairs several things counts for what its subject names first.

## What the words mean

- **impossible**: this defect has no place to be. The table says what rules it out: a type, one place that decides, one thread, one connection, no second client that has to be kept alike.
- **tested**: the new version is right, and a test that was there before this comparison covers it. Where the table says "planted", the defect was put into the code and that test failed.
- **right, untested**: the new version is right, and no test would have noticed the defect. A test was written.
- **there**: the new version had the defect, or the same mistake in another place. It is repaired, with a test.
- **no such function**: the new version does not have what was broken.
- **unsure**: could not be decided.

## Counts

| verdict | defects | proved by planting |
|---|---|---|
| tested | 32 | 26 |
| impossible | 30 |  |
| right, untested | 19 | 19 |
| there | 12 | 9 |
| no such function | 6 |  |
| unsure | 1 |  |

For 54 of the 63 that a test covers, the defect was put into the code and the test failed. The ten in the browser were planted one at a time, the others in groups of two to nineteen in one run; a test was counted for the defect whose behaviour it asks about. 3 more failed on the code as it was before the repair.

Kinds of test: the app with the pretend server 31, the server 14, the page in real browsers 12, one part alone 5. Half of these tests take less than 0.4 s, the slowest 19 s, measured while other work ran on the same computer. Building the tests takes minutes and is not in these numbers.

## What was there

The worst first. All are repaired, each with a test that fails when the defect is in the code.

1. **A request of the account before went out again in the name of the next one** (27a163e1). Whoever signed out and in as somebody else after a broken connection could have the last message of the first account sent as the second.
2. **A blocked person learned of the block, or the one who blocked went on reading them** (0c53e96e, 623490a3). New messages of a blocked person stay with them. What they did to messages from before the block did not: a changed text, a reaction, a vote, the words and the cover of a picture, a pin all reached the other one. The old version had refused the edit, which told the blocked person. Now all of it works for them and nobody else sees it, except the pin, which is refused with the same words as a call to somebody who does not take it.
3. **Each further sign-in brought ten more guesses at the password** (ed99264d), and a home with several IPv6 networks counted as several places.
4. **A server that greets and then hangs up was asked again without a pause** (a2c41346).
5. **The title of a post stood in notices although its forum has a warning before it** (5a0795e2, bb3184d5), in the client and in the push message.
6. **A notice that the browser never confirmed held back all later ones** (57a3118e).
7. **After a refused form the keyboard was nowhere** (9a718e5d).
8. **The short message in a call covered the text field** (f235a648).
9. **The focus could not be seen when the system paints with a few colours of its own** (d990cf5f).
10. **The offline page and the first moment of the app had the wrong colours when the theme follows the system** (d8290bf9).

## Found on the way

Not among the hundred, but found while looking for them. Both are repaired now.

- **A post in a forum with a warning could not be opened from a notice or a link.** The button confirmed the warning for the post, the warning belongs to the forum, and the server refused. The pretend server that the app's tests talk to accepted it, so no test could notice. It refuses now like the real one.
- **In Safari on a Mac a right click on a name or on a server opened no menu.** Safari marks the word under the press first, and the page took that for text that somebody had marked. Two tests in WebKit had failed because of it. Somebody who tried the app found it at the same time, and their repair is the one that stayed.

Missing without a decision about it in [decisions.tsv](../functions/decisions.tsv):

- A screen reader does not hear how many emoji or search hits there are (5efed1c6).
- The rows of the member list do not say their place and how many there are (77e501b0).

## What surprises

- **"Tested" and "right" are far apart.** Many functions had a test with their number on it that did not look at what had broken in the old version. A list of functions with a test for each says that each was run once, not that its mistakes would be found.
- **Rules between two functions are where the new version was wrong**: a block and an old message, a warning and a notice, a change of account and a lost connection. Each function alone was right and tested. The old version had its defects in the same places.
- **Some tests looked at nothing.** In the browser tests a helper that should say which element has the focus returned the text of the whole page when none had it, and three waits were given a function that always counts as true. Five tests passed whatever the page did. Planting a defect showed it; reading had not.
- **The pretend server is a second place to be wrong.** The app's tests are fast because they talk to a stand-in. Where it is more patient than the server, a defect passes.
- **Tests about rules for everything found three mistakes in these repairs.** One repair read a whole table for each search, and the test that counts the pages each command reads refused it. The repair for blocked people brought a table of its own, and the tests that go through all tables asked what becomes of its rows when a person leaves and whether they are in the archive. Nobody had to think of these questions again.
- **Most of what is "impossible" comes from three decisions, not from the language**: one connection on which everything comes in order, one process that holds the state, and one client for web and desktop. A version in Rust and TypeScript could have made the same three.

## What the numbers do not show

- The new version was written with the repaired old version at hand: its list of functions, its texts, its rules. Many of these defects were known before the first line. That makes it look better than a language or a design would. It cannot be told apart here how much each did.
- The hundred are defects that somebody noticed in the old version. Defects that only the new version has are not in them, and neither are those that nobody has found in either.
- The new version has had no users. The old one has been used for months, and many of these reports come from that.
- "Impossible" is a judgement from reading the code. Nobody can run a proof of it. It says that this defect in this form has no place to be, not that the function has no defects.
- Whoever judged also works on the new version, and is a program. The planted defects are the part that does not depend on the judge.
- A planted defect is one way to make the mistake, chosen by somebody who knew the tests. A test that finds it may miss another way.
- The old version's tests were not run. Of the hundred commits 85 also touch a test, so the old version would probably find most of these defects today. What this comparison shows is what each version did before it knew the defect, and for the new version not even that, see the first point.
- Real devices, real browsers' notices, Windows and Linux desktops were not used. Defects there are judged from the code and its tests.

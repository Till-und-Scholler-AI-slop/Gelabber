# The simulated town, planted defects, and what a title claims

`sim` runs the real server and four real clients of three people in one process, on a simulated network, clock and
disk. At every rest a client that lived through all of it has to equal one that starts now, a stranger who sends what
others asked for gets nothing but `Missing`, and no text reaches anybody who may not read it. Between the rests happens,
in random order:

- **Hands** press, type, drag and draw whatever a screen offers, the least used first (`hands.blood`). They write into
  forms what the forms ask for: dates, codes out of an app, links they were given.
- **Walks** open any address of the app, by a link or by typing it into the browser, the least visited first
  (`streets.blood`).
- **Programs** of the same people send any command with whatever fits into it. The compiler makes the list from the types
  (`model.forms`), so nothing has to be written down here for a new one (`clerks.blood`).
- **Robots** post to webhooks and use the interface for bots, with the secrets that people were given (`robots.blood`).
- **Visitors** without an account read the public pages and write to those who run the server (`visitors.blood`).
- **Landlords** change roles, lists and rooms past every screen (`landlords.blood`).
- The network breaks, and the server loses power.

A town starts furnished: a forum with a post, a poll, a plan, a hook, a bot, an emoji, a template, a drawing, reports, an
office with its papers (`furniture.blood`). Outside stand a website with previews, a GIF service, a push service and a
provider of accounts (`outside.blood`).

```sh
blood test sim                                        # eight towns, with every landing
tools/build.sh tools.sim.main && .out/tools.sim 0 200 # 200 seeds of 200 deeds; a failure is cut down to its cause
.out/tools.sim 0 200 100 0                            # 200 seeds of 100 deeds, and no failure is cut down
.out/tools.sim 41 1 100                               # one town, told line by line
```

After 200 seeds or more it also names the commands that nobody sent, and those that nobody ever got a yes to. What cannot
be reached stands in `OUT_OF_REACH` (`ways.blood`) with its reason. Another list or another number of deeds makes another
town out of the same seed, so a seed names a failure only for the state in which it was found.

No camera and no screen is in the town, so nobody goes live and no still picture of a Live is there: `media.sim` plays the
moving pictures and `srv/calls/stills_tests.blood` the still ones.

What a new subject has to do for it:

- **Mostly nothing.** New controls on the screen are used, new commands are repeated by strangers, new state in `Core`
  shows on the screen of the client that starts anew.
- A new service of the server gets its stand-in in `Machine` and a place in `Works` (`sim/town.blood`).
- A new `Fx` that answers with an `Input` gets an arm in `Device.perform` (`sim/device.blood`).
- A command that carries text to a new place gets an arm in `spot_of` (`sim/secrets.blood`), and a new kind of place one
  in `reads_from`. That function repeats the rules of `pkg rights` on purpose and without looking at it.
- A right that changes in a new way gets an arm in `rule` (`sim/landlords.blood`).
- Something that a program can only do when something else exists gets that into `furnish` (`sim/furniture.blood`).
- A field that takes only special words gets an arm in `word_for` or `number_for` (`sim/clerks.blood`).

`tools/mutate.py PACKAGE_DIR --suite own=PACKAGE_DIR --suite sim=sim` plants defects one by one in the files
here, puts them back, and says which suite finds each. A defect that nobody finds is a missing test, or code that does
nothing. For hundreds of them there is `tools/plant.py`: it puts each behind a switch, so one
build has them all, and it finds out which tests go through the place of a defect, so that only those need to run.

`tools/progress` leaves a function open when it has a client and a server side and tests claim only one.
`tools/claims.py --read MSG-062` prints the function with its rules and the tests below it, for the question
no script answers.

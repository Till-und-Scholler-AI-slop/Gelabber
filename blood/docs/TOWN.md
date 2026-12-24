# The simulated town, planted defects, and what a title claims

`sim` runs the real server and four real clients of three people in one process, on a simulated network, clock and
disk. The people press whatever their screens offer, the network breaks, the server loses power, somebody changes roles
and lists meanwhile. At every rest a client that lived through all of it has to equal one that starts now, a stranger who
sends what others asked for gets nothing but `Missing`, and no text reaches anybody who may not read it.

```sh
blood test sim                                        # eight towns, with every landing
tools/build.sh tools.sim.main && .out/tools.sim 0 200 # 200 seeds of 200 deeds; a failure is cut down to its cause
.out/tools.sim 41 1 100                               # one town, told line by line
```

What a new subject has to do for it:

- **Mostly nothing.** New controls on the screen are used, new commands are repeated by strangers, new state in `Core`
  shows on the screen of the client that starts anew.
- A new service of the server gets its stand-in in `Machine` and a place in `Works` (`sim/town.blood`).
- A new `Fx` that answers with an `Input` gets an arm in `Device.perform` (`sim/device.blood`).
- A command that carries text to a new place gets an arm in `spot_of` (`sim/secrets.blood`), and a new kind of place one
  in `reads_from`. That function repeats the rules of `pkg rights` on purpose and without looking at it.
- A right that changes in a new way gets an arm in `rule` (`sim/landlords.blood`).

`tools/mutate.py PACKAGE_DIR --suite own=PACKAGE_DIR --suite sim=sim` plants defects one by one in the files
here, puts them back, and says which suite finds each. A defect that nobody finds is a missing test, or code that does
nothing.

`tools/progress` leaves a function open when it has a client and a server side and tests claim only one.
`tools/claims.py --read MSG-062` prints the function with its rules and the tests below it, for the question
no script answers.

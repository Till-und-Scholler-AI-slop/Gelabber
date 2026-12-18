# Common passwords

`xato-net-10-million-passwords-10000.txt` lists the 10,000 most common
passwords of Mark Burnett's 10 million password set, one per line, most
common first. The API refuses a new password that matches a line, compared
in lower case (`backend/api/src/auth/validate.rs`, field code `too_common`).
Lines shorter than eight characters never match, since shorter passwords are
already refused for their length.

- Source: SecLists, `Passwords/Common-Credentials/xato-net-10-million-passwords-10000.txt`
  at commit `2c7167351fd21706c6ea1cace7aef56d2b09361e`
  (https://github.com/danielmiessler/SecLists).
- License: `LICENSE.txt` (MIT).

The file is the upstream file, unchanged. To check it:

```sh
curl -sL https://raw.githubusercontent.com/danielmiessler/SecLists/2c7167351fd21706c6ea1cace7aef56d2b09361e/Passwords/Common-Credentials/xato-net-10-million-passwords-10000.txt \
  | cmp - backend/shared/data/common-passwords/xato-net-10-million-passwords-10000.txt
```

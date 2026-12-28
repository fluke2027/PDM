# The extension for Firefox

It is made from the same files as the one for other browsers, in `extension/`. `manifest-changes.json` lists what is different for Firefox, and `pack.ps1` puts the two together in `dist/firefox/PDM-firefox.xpi`.

Firefox only keeps extensions that Mozilla has signed. PDM carries the signed file, `pdm.xpi`, inside it, and offers Firefox in its list of browsers only if there is one.

**A new version** is only needed when something in `extension/` has changed:

1. Run `pack.ps1`, test the result with `tests/firefox-test.ps1`, and upload it at https://addons.mozilla.org/developers/ as a new version ("On your own").
2. Save the signed file as `firefox/pdm.xpi`, and build PDM.
3. Test the signed file: `tests/firefox-test.ps1 -Browser <path to firefox.exe> -Signed firefox/pdm.xpi` adds it the way a user does.
4. Attach it to the release as `PDM-Firefox-<version>.xpi`, and add its version, address and SHA-256 to `updates.json`. Firefox looks there for updates.

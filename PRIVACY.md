# Privacy

Froxel collects no personal data and sends no telemetry. It has no accounts,
no ads, and no analytics or crash-reporting services.

## Phones and tablets

The iOS and Android apps make no network connections. Your models and
renders stay on the device, in the app's own documents folder on iOS and in
`Documents/Froxel` (Android 11 and newer) or the app's folder under
`Android/data` on Android. The app's log stays in the app's own folder. They
leave the device only when you share or copy a file yourself. Other apps you
gave access to all files can read `Documents/Froxel` and any other folder you
save into.

## Children

Froxel does not knowingly collect any information from anyone, including
children under 13. The phone apps have no ads, no in-app purchases, no
accounts, and no links that leave the app, so a child can use them without
sharing anything.

## Desktop

The desktop app opens network connections only when you ask for them: the
`--control` and `--bridge` ports listen on `127.0.0.1`, and
`froxel mcp --connect` connects to the address you pass it. Nothing is sent
anywhere else.

## Browser

The browser version runs on your device. The page loads its own files from
the site that hosts it and makes no other connection: nothing you open, draw,
or save is uploaded. Documents, settings, and recovery copies stay in this
browser's storage for that site. Clearing the site's data or closing a
private window deletes them, and a browser may delete them itself (Safari
after seven days of browsing without using the site), so download the files
you want to keep. There are no cookies and no trackers.

The page at <https://theromis.github.io/Froxel/app/> is hosted by GitHub Pages. As with
any web server, GitHub sees the address of a computer that loads it, and says
that it logs IP addresses for security (its privacy statement applies).

## Contact

Questions about this policy:
[open an issue](https://github.com/theromis/Froxel/issues).

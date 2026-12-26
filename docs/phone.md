# KopiaLens on a phone or tablet

You can open KopiaLens from a phone or tablet on your network, to check your backups, find a file, or start a backup. This page explains how to reach it and what looks different on a small screen.

## Open it

1. Let other devices reach KopiaLens: set **Settings → Remote access** to **These addresses** or **Anyone on the network**, then restart KopiaLens ([Remote access and HTTPS](remote-access.md)). Docker and server installs already allow this.
2. Turn on sign-in, because anyone who reaches that address can otherwise open KopiaLens ([Sign-in and your account](sign-in.md)).
3. On the phone, open the address of the computer running KopiaLens with its port, for example `http://192.168.1.10:7123`.

## Put it on the home screen

KopiaLens can have its own icon and open full screen, like an app. The phone needs to reach it over HTTPS with a certificate it trusts, for example through a [reverse proxy](guide-reverse-proxy.md).

- **Android (Chrome):** open the browser's menu and tap **Add to Home screen**, then **Install**.
- **iPhone and iPad (Safari):** tap **Share**, then **Add to Home Screen**.

Over plain HTTP you can still add the icon, but it may open in a normal browser tab.

## On a phone

- **Tabs:** the bar at the bottom has **Dashboard**, **Snapshots**, **Tree**, **Search** and **Tasks**. The menu button at the top left opens a side bar with every tab, your repositories, Settings and Help.
- **Lists:** each row is a card with its most important values. Tap a card to open it. The **…** button on a card has everything a right-click has on a computer.
- **Panels:** a panel fills the screen. Close it with its **×**.
- **Files:** a file's name comes first, with its folder on the line below.

To delete several snapshots at once, use a computer. On a phone, delete them one at a time from each card's **…** menu.

A narrow window on a computer uses the same layout.

## On a tablet

A tablet shows the same layout as a computer. Rows have a **…** button, because there is no right-click, and the areas you tap are larger.

## Related

- [Remote access and HTTPS](remote-access.md)
- [Sign-in and your account](sign-in.md)
- [Tables](tables.md)

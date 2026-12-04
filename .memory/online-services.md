# Online services

Axolot calls a few web services. Each call identifies itself with a User-Agent that names
Axolot and its repository URL, never a person.

- **Openverse** (the Home background search; only CC0 and public-domain pictures). Anonymous
  limits are about 100 requests per minute and 1,000 per day per IP. The app filters out
  mature, flagged and cut-out pictures.
- **Wikimedia Commons thumbnails:** only the standard widths work (330, 500, 960, 1280, 1920,
  3840). Requests sent in parallel get HTTP 429, so fetch them one at a time.
- **The background gallery** (21 CC0 and public-domain photos): the app ships small previews,
  and the full 1920x1080 pictures are on the documentation site with their SHA-256. Each
  photo's license was checked against its source.
- **PSN sign-in:** after signing in, Sony's last page is often blank or shows only the word
  "redirect". That is the right page: the user copies its address into the app.
- **Updates:** the app asks GitHub Releases for the newest version. Each release ships its own
  `SHA256SUMS.txt`.

# DateAPP visual direction: a shared album

Treat the home screen like the cover of a private album, not a dashboard. Lead with the pair and their shared image, then the relationship date and whether location is being shared. The four bottom destinations are Home, Gallery, Map, and Profile; a single labeled action starts a photo from Home or Gallery. Welcome/auth and pairing sit outside the main navigation when no shared space is available.

| Role | Light | Dark |
|---|---|---|
| Background | Cream `#FFF7EF` | Plum-black `#20191F` |
| Surface | Rose cream `#FFFDFB` | Warm plum `#2D222B` |
| Text | Ink `#302329` | Cream `#F8EAE7` |
| Secondary text | Muted plum `#6F515A` | Soft mauve `#E1C8D2` |
| Primary / on-primary | Terracotta `#97463D` / `#FFFFFF` | Soft rose `#F3ABA1` / `#52251F` |
| Accent surface / on-accent | Lavender `#EBE0F4` / `#4D395C` | Lavender plum `#46344E` / `#F1DBFA` |

Use platform sans for controls and body copy; reserve serif for the album title and large day count. Start from an 8-point spacing rhythm and 20–24 px radius on image and chapter surfaces. Keep the form and privacy surfaces plain. Never encode “sharing”, “expired”, or “off” only by color. Use content that reflows at large text scales, at least 48 dp touch targets and controls with accessible names. Honor reduced motion through platform settings.

Location sharing shows an explanation before the system permission and offers a visible off switch in both Map and Privacy. Distinguish disabled, partner not sharing, no fresh fix, permission denied, and service error. No map should appear behind a permission request that implies a location was already collected. Show freshness and an explicit offline/retry state. Gallery and Home distinguish an empty album from a failed request; do not substitute stock photos for real user content.

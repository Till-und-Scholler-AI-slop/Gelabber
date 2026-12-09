# Tokyo Night Terminal Landing Assets (GEL-535)

Self-hosted production WebP assets for the Gelabber public landing page (`web/src/public/LandingPage.tsx`), derived from the approved Option B comp (`.impeccable/mocks/comp-2.png`) and verified against `impeccable build-phase check-plate`:

| File | Dimensions | Role | Origin & Provenance |
| --- | --- | --- | --- |
| `bg-scanline.webp` | 300×220 | Seamless midnight monitor glass scanline tile | Mirror-tiled patch sampled from the deep Tokyo Night glass ground (`score: 0.9994`). |
| `stream-mira.webp` | 1218×702 | Live co-op ARPG gameplay preview inside `#Sofa` voice room | Generated via Gemini image generation from approved crop with all overlay labels removed (`score: 0.7968`). |
| `stream-jonas.webp` | 1218×702 | Live midnight neon racing gameplay preview inside `#Sofa` voice room | Generated via Gemini image generation from approved crop with all overlay labels removed (`score: 0.8772`). |
| `stream-lena.webp` | 1218×702 | Live voxel sandbox gameplay preview inside `#Sofa` voice room | Generated via Gemini image generation from approved crop with all overlay labels removed (`score: 0.8215`). |

The real application chat screenshots remain at `/images/landing/app-de.png` and `/images/landing/app-en.png` (captured by `web/scripts/landing/shot.mjs` and verified by `web/src/public/landingImage.test.mjs`).

# Deployment branding

RustShare accepts these deployment-wide build-time values:

| Variable                 | Default         | Notes                                           |
| ------------------------ | --------------- | ----------------------------------------------- |
| `VITE_BRANDING_NAME`     | `RustShare`     | Plain-text product name, at most 60 characters. |
| `VITE_BRANDING_LOGO_URL` | unset (no logo) | Same-origin path such as `/branding/logo.svg`.  |
| `VITE_BRANDING_THEME`    | `rustshare`     | One of `rustshare`, `ocean`, or `forest`.       |

Invalid values fall back to the RustShare defaults. Place a configured logo in `frontend/static/branding/` before building.

These values are compiled into the frontend and are shared by every tenant in that deployment. Changing them requires a frontend rebuild and redeploy; there is no live admin editor or tenant-specific branding persistence in this slice.

## Building the bundled image

The backend image's `frontend-builder` stage forwards all three variables as Docker build arguments. `docker-compose.yml` passes them from the shell or the root `.env` file:

```sh
VITE_BRANDING_NAME="Example Org" \
VITE_BRANDING_LOGO_URL="/branding/logo.svg" \
VITE_BRANDING_THEME="ocean" \
docker compose build backend
docker compose up -d backend
```

To build the image directly instead:

```sh
docker build -f docker/backend.Dockerfile \
  --build-arg VITE_BRANDING_NAME="Example Org" \
  --build-arg VITE_BRANDING_LOGO_URL="/branding/logo.svg" \
  --build-arg VITE_BRANDING_THEME="ocean" \
  -t rustshare-backend .
```

Leaving a variable unset or empty keeps its default, so existing builds are unchanged.

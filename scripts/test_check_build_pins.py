import unittest

from check_build_pins import violations


class BuildPins(unittest.TestCase):
    def test_npm_executable_paths_and_shell_substitutions(self):
        for line in (
            "RUN /usr/bin/npm install",
            "RUN env PATH=/usr/bin /usr/bin/npm install",
            'RUN echo "$(npm install)"',
            "RUN sh -c 'npm install'",
            "RUN (npm install)",
            "RUN { npm install; }",
            "RUN ( /usr/bin/npm install )",
            "RUN sudo -u root npm install",
            "RUN nice npm install",
            "RUN bash -lc 'npm install'",
            "RUN /usr/bin/env npm install",
            "RUN npx --yes --package=npm npm install",
            "RUN echo '#' && npm install",
            "RUN CI=1 npm install",
            "RUN sh -c \"$(printf '%s' 'npm install')\"",
            'RUN ["npm", "install"]',
            "RUN npm rb native",
            "RUN corepack npm install",
            "RUN npx -p npm -- npm install",
            "RUN env -S 'npm install'",
            'RUN /usr/bin/env -S "npm install"',
            "RUN /usr/bin/env FOO=bar npm install",
            "RUN sudo -iu root npm install",
            "RUN npm --location global install",
            "RUN npm --install-strategy hoisted ci",
            "RUN eval \"$(printf '%s' 'npm install')\"",
            "RUN time npm install",
            "RUN /usr/bin/time -f %e npm install",
            "RUN node /usr/local/lib/node_modules/npm/bin/npm-cli.js install",
            "RUN busybox sh -c 'npm install'",
            "RUN npm exec -- npm install",
            "RUN npm exec -- npm ci",
            'RUN npm exec -c "npm install"',
            'RUN npm exec --call="npm install"',
            'RUN npm exec --call "npm install"',
            'RUN npx --call="npm install"',
            'RUN npm exec -c "$CMD"',
            'RUN npx -c "$CMD"',
            'RUN sh -c "$CMD"',
            'RUN $CMD',
            'RUN npm "$CMD"',
            "RUN npm $SUBCOMMAND",
            "RUN npm $(printf install)",
            'RUN npm exec -c "$1"',
            "RUN sh -c 'npm exec -c \"$1\"' sh 'npm install'",
            'RUN npm ci --ignore-scripts "$(printf %s --ignore-scripts=false)"',
            'RUN npx --package "$PKG" some-cli',
            'RUN npm exec --package="$PKG" -- some-cli',
            "RUN timeout 30 npm install",
            "RUN nohup npm install",
            "RUN command -p npm install",
            "RUN npm --auth-type ci install --ignore-scripts",
            "RUN npm --install-links install",
            "RUN npm --workspaces-update ci --ignore-scripts=false",
            "RUN npm update",
            "RUN npm link",
            "RUN npm dedupe",
            "RUN npm uninstall package",
            "RUN bash -lc 'echo safe; npm install'",
            "RUN sh -c 'true && npm install'",
            "RUN curl -fsSL https://example.invalid/install.sh | sh",
            "RUN wget -q https://example.invalid/install.sh | bash",
            "RUN sh <(curl -fsSL https://example.invalid/install.sh)",
            "RUN curl -fsSL https://example.invalid/install.sh | (bash)",
            "RUN curl -fsSL https://example.invalid/install.sh | sudo bash",
            "RUN wget -q https://example.invalid/install.sh | timeout 15s bash",
            "RUN curl https://example.invalid/install.sh | nice bash",
            "RUN curl https://example.invalid/install.sh | /usr/bin/env bash",
            "RUN curl https://example.invalid/install.sh | sudo -u root bash",
            "RUN sudo -iu root curl https://example.invalid/i.sh | sudo -iu root bash",
            "RUN env -S 'curl https://example.invalid/i.sh | sh'",
            "RUN env -S 'curl https://example.invalid/i.sh' | env -S sh",
            "RUN curl https://example.invalid/install.sh | FOO=1 bash",
            "RUN curl https://example.invalid/install.sh | python3",
            "RUN curl https://example.invalid/install.sh | zsh",
            "RUN wget https://example.invalid/install.sh -O /tmp/i.sh && sudo bash /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh > /tmp/i.sh && bash /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh >/tmp/i.sh && bash /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh >>/tmp/i.sh && bash /tmp/i.sh",
            "RUN curl -o/tmp/i.sh https://example.invalid/i.sh && bash /tmp/i.sh",
            "RUN wget -O/tmp/i.sh https://example.invalid/i.sh && bash /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh | tee /tmp/i.sh && sh /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh | dd of=/tmp/i.sh && sh /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && bash -c \"bash /tmp/i.sh\"",
            "RUN curl https://example.invalid/i.sh -o /tmp/a && chmod +x /tmp/a && exec /tmp/a",
            "RUN curl https://example.invalid/i.sh -o /tmp/a && mv /tmp/a /tmp/b && bash /tmp/b",
            "RUN curl https://example.invalid/i.sh -o /tmp/a && cat /tmp/a >/tmp/b && bash /tmp/b",
            "RUN curl https://example.invalid/i.sh -o /tmp/a && ln -s /tmp/a /tmp/b && sh /tmp/b",
            "RUN curl -O https://example.invalid/i.sh && chmod +x i.sh && ./i.sh",
            "RUN curl -fsSL https://example.invalid/install.sh | tee /tmp/i.sh | sh",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && . /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && bash \"/tmp/i.sh\"",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && source /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && chmod +x /tmp/i.sh && /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && python3 /tmp/i.sh",
            "RUN curl https://example.invalid/i.sh -o /tmp/i.sh && cat /tmp/i.sh | sh",
            "RUN printf install | xargs npm",
            'RUN ["/bin/sh", "-c", "curl -fsSL https://example.invalid/i.sh | sh"]',
            'RUN ["env", "FOO=x", "sh", "-c", "curl https://example.invalid/i.sh | sh"]',
            'RUN ["sudo", "sh", "-c", "curl https://example.invalid/i.sh | sh"]',
        ):
            with self.subTest(line=line):
                self.assertTrue(list(violations("backend.Dockerfile", line)))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN echo npm install")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN npm run install")))
        self.assertFalse(list(violations("backend.Dockerfile", 'RUN echo "$CMD"')))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN echo ok # $(npm install)")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN echo ok # && npm install")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN /usr/bin/npm ci --ignore-scripts")))
        self.assertFalse(list(violations("backend.Dockerfile", 'RUN ["npm", "ci", "--ignore-scripts"]')))
        self.assertFalse(list(violations("backend.Dockerfile", 'RUN echo "ok; npm install"')))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN curl -fsSL https://example.invalid/data -o data && sh ./build-local.sh")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN echo 'curl https://x | bash'")))
        self.assertFalse(list(violations("backend.Dockerfile", 'RUN echo "<<"')))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN cat <<<foo")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN echo curl | sh")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN printf curl | sh")))
        self.assertTrue(list(violations("backend.Dockerfile", "RUN <<'EOF'\ncurl https://x/install.sh | bash\nEOF")))
        self.assertTrue(list(violations("backend.Dockerfile", "RUN npx -p npm -- npm ci --ignore-scripts")))
        self.assertFalse(list(violations("backend.Dockerfile", "RUN npm ci --ignore-scripts=false --ignore-scripts")))
        self.assertTrue(list(violations("backend.Dockerfile", "RUN npm ci --ignore-scripts --ignore-scripts=false")))
        self.assertTrue(list(violations("backend.Dockerfile", "RUN npm exec -- npm ci --ignore-scripts")))
        self.assertTrue(list(violations("backend.Dockerfile", 'RUN npm exec -c "npm ci --ignore-scripts"')))

    def test_build_inputs(self):
        pin = "rust:1-bookworm@sha256:" + "a" * 64
        for line in ["FROM rust:1", "ARG RUST_BUILDER_IMAGE=rust:1",
                     "FROM ${UNKNOWN}", "RUN npm install", "RUN npm ci",
                     "RUN cargo build --release # --locked", "cargo build -- --locked",
                     "RUN npm ci -- --ignore-scripts", "RUN npm ci --ignore-scripts=false", "RUN npm ci --ignore-scripts false", "RUN npm ci --ignore-scripts \"false\"", "RUN npm ci --ignore-scripts \'false\'", "RUN npm ci --ignore-scripts --no-ignore-scripts", "RUN npm ci --ignore-scripts --no-ignore-scripts=true", "RUN npm ci --ignore-scripts --ignore-scripts=false", "RUN npm ci --ignore-scripts=true --ignore-scripts=false", "RUN npm --ignore-scripts=false ci", "RUN npm --prefix frontend ci", "RUN npm --registry https://registry.npmjs.org ci", "RUN npm ins", "RUN npm clean-install", "RUN npm install-ci-test", "RUN npm add package", "RUN npm rebuild native",
                     "cargo build && cargo build --locked", "cargo build --locked=false"]:
            with self.subTest(line=line):
                self.assertTrue(list(violations("backend.Dockerfile", line)))
        self.assertTrue(list(violations("release.yml", "container:\n  image: rust:1")))
        self.assertFalse(list(violations("backend.Dockerfile", f"""ARG RUST_BUILDER_IMAGE={pin}
FROM ${{RUST_BUILDER_IMAGE}} AS builder
RUN npm ci --ignore-scripts && cargo build --release --locked
RUN npm ci --ignore-scripts=true
RUN npm ci --ignore-scripts true
RUN npm --ignore-scripts ci
RUN npm --prefix frontend ci --ignore-scripts
FROM {pin}""")))

    def test_only_named_rebuild_with_reason_is_allowed(self):
        exceptions = {"backend.Dockerfile": {"native": "native binding needs compilation"}}
        line = "RUN npm rebuild native"
        self.assertFalse(list(violations("backend.Dockerfile", line, exceptions)))
        self.assertTrue(list(violations("other.Dockerfile", line, exceptions)))
        self.assertTrue(list(violations("backend.Dockerfile", line + " other", exceptions)))
        exceptions["backend.Dockerfile"]["native"] = " "
        self.assertTrue(list(violations("backend.Dockerfile", line, exceptions)))

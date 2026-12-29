# Agent Hotkeys

**Developer tool** · Source under review

Configure keyboard shortcuts for Windows desktop actions with a structured action manifest.

[Current scope](docs/STATUS.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md)

## Try a small example

Start with [`examples/node-react/.agent-hotkeys.example.yaml`](examples/node-react/.agent-hotkeys.example.yaml).

Read the example accelerator and target before enabling it. Try a harmless shortcut, check a duplicate registration and unregister it before leaving the test session.

## Scope and data

Start with an action that has no side effects. A web build does not verify Windows shortcut registration or collision handling.

Use fictional inputs in a separate workspace. Keep credentials, personal data, exports and backups outside the checkout.

## Check the source

Use Node 24.22.1 or a compatible later 24.x release and `pnpm@12.11.2`. See [package scripts](package.json) for the available checks. Start in a clean checkout at the repository root.

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm run check:public
```

Runs type checks, lint, unit tests and a web build. Native keyboard, driver and desktop acceptance remain separate. This command uses the checked-out source and its declared dependencies. It needs no additional repository access.

These checks cover selected components. See [validation boundaries](docs/STATUS.md) before using the results to assess a release.

Use pnpm for the browser harness. Its [compatibility patch](patches/domutils@4.1.2.patch) makes the node predicates from domhandler available to the selector adapter in WebdriverIO. npm alone does not apply that patch.

## License

[Source-available evaluation](LICENSE) applies to the original project material. Third-party components retain their own terms.

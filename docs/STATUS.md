# Agent Hotkeys · Current scope

Configure keyboard shortcuts for Windows desktop actions with a structured action manifest.

Start with an action that has no side effects. A web build does not verify Windows shortcut registration or collision handling.

## Validation boundaries

Start with the [source instructions](../README.md) and the [example or implementation](../examples/node-react/.agent-hotkeys.example.yaml). Compare the observed result with the expected behavior before relying on it.

Run `python scripts/check-public-source.py` with Python 3.10 or later for an offline link and inventory check. It does not install dependencies, start a service or validate application behavior.

## Test references

- [`src/components/SettingsView.test.ts`](../src/components/SettingsView.test.ts)
- [`src/components/ShortcutField.test.ts`](../src/components/ShortcutField.test.ts)
- [`src/hooks/useDesktopShortcuts.test.ts`](../src/hooks/useDesktopShortcuts.test.ts)

## Reporting results

Record the commit, operating system, tool versions, exact command and observed output. Distinguish source checks from interactive use, installation and release qualification. Mark checks that require unavailable inputs as unverified.

## Native test dependencies

Use the pnpm version in the root manifest and keep its frozen lock for the primary development path. Do not mix installers in one working tree. Run Windows acceptance only in a disposable environment with trusted local test inputs. Browser and driver provisioning bring additional dependencies for downloads, extraction and parsing. Review the WebdriverIO toolchain before running native tests or distributing a build. The web build does not require a live driver session.

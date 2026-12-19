# Writing style for these docs

Every page in `docs/` follows these rules. They exist because readers come here to get something done, and padding slows them down. Several rules target habits common in machine-generated text, drawn from the [Dynatrace style guide](https://styleguide.dynatrace.com/docs/best-practices/remove-ai-writing-patterns-from-content) and [GitBook's notes on AI-written docs](https://www.gitbook.com/blog/fix-ai-generated-documentation).

## Say what the page is in the first sentence

Bad: "In today's world of peer-to-peer networking, configuration plays a key role."
Good: "This page lists every setting in `settings.toml` and its default."

## Skip transitions that carry no information

Bad: "Now that we've covered building, let's dive into running the client."
Good: start the next section with its first instruction.

## Don't argue against a claim nobody made

Bad: "The listening port isn't just a number; it's your gateway to other peers."
Good: "Other peers connect to you on the listening port."

## Don't end a section by repeating it

Bad: "In summary, the codec reads a length, then a code, then the payload."
Good: stop after the last useful sentence.

## No marketing words

Leave out *seamless*, *powerful*, *robust*, *blazing fast*, *cutting-edge*, *effortless*. If something is fast, give the number.

Bad: "A blazing fast search experience."
Good: "Search results appear as peers send them, usually within two seconds."

## No emoji in headings

Bad: "## 🚀 Getting started"
Good: "## Getting started"

## Use one term for one thing

Pick the word from the glossary below and keep it. Switching between "peer", "user" and "client" for the same thing makes readers wonder whether they differ.

## Show only commands you ran

Every command in a page has been run on the platform the page covers, and any output shown is copied from that run. If a command needs a placeholder, write it in capitals: `cargo run -p slsk-tui -- --user YOUR_NAME`.

## Write for the reader

Second person, present tense, short sentences. "Run `cargo test`" beats "The test suite may be executed by running `cargo test`."

## Back up protocol claims

When a page states how the Soulseek protocol behaves, link the section of the [Nicotine+ protocol document](https://nicotine-plus.org/doc/SLSKPROTOCOL.html) or name the test that proves it.

## Glossary

- **peer**: another Soulseek user's client that we connect to directly.
- **share**: a folder on your disk that other peers can browse and download from.
- **transfer**: one file moving between you and a peer, in either direction.
- **room**: a public or private chat channel on the server.
- **token**: a number that ties together the messages belonging to one search or transfer.
- **access token**: the secret an app sends to attach to `seekd`. Always "access token" on first mention, so it isn't read as the protocol token.

# Purira 
Purira is an AI chat companion.
This repository contains the back-end server components for Purira. 
The front-end desktop app can be found at https://github.com/nikolajkb/purira_client*.

## Features
- Responding to messages sent by the user.
- Responding with multiple messages.
- Sending messages without user input.
- Receiving and responding to images.
- Database for storing message history.
- Long term memory using Graphiti. (graph database)
- Summarization of messages.
- Responding with different moods.

## Architecture
<img width="722" height="552" alt="architecture" src="https://github.com/user-attachments/assets/1eb440d2-9e40-4ba7-912b-6570211ee5c0" />

## Setup
**Prerequisites**
- Docker and Docker Compose (for containerized deployment)
- OpenAI API key
- Rust (only if running without Docker.)

Clone the repository and run docker compose up.

After the server is running, you can run the client and start sending messages.

## Development
**Create and start docker containers (server, graphiti, neo4j)**
docker compose up

**Rebuild server**
docker compose up -d --build purira-server

**run rust tests**
cargo test

**run tests without graphiti integration testing**
cargo test --lib

## Future improvements
There are some things that I think could be improved about the system.
- The architecture works at the current scale. But if I were to continue adding features I would need to take a step back and refactor some stuff.
- More tests. Right now the test coverage is quite low.

Also, I have more ideas for features I want to make.
- Better summarization of messages. Perhaps discovering chucks of messages that are part of a conversation instead of just taking them X messages at a time.
- Make an "action" parameter in addition to the mood so that Purira can "do" something as a response to a message.
- Tweaking the default personality. I feel like the way that Purira speaks right now is not quite like a natural conversation. It is a bit too "witty", like a character on a sit-com rather than a real person.
- Adding more background actions.
- Making the background actions trigger in a more natural way than just a timer.

## License
AGPL-3.0

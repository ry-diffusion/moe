# Antigravity goes through an adapter of ours, which gives it the script by a custom agent with no tools (amends ADR 0216)

Status: accepted
Date: 2026-12-31
Card: MOE-1550

## Context

agy speaks ACP by itself, so Moe started `agy acp` with nothing in between, and it kept its own tools: no contract held it, its steps were not the ones of the other agents, and its first request had about 29,500 tokens. agy takes the MCP servers of a session, and custom agents in Markdown that say which tools they have.

## Decision

`moe acp agy` runs `agy acp` as the other two adapters run theirs, and Moe treats the three the same way. In a conversation by scripts agy starts with `--agent=moe-script`, a file Moe keeps in ~/.gemini/config/agents (hidden from the lists of agy) with `tools: []`: it has no tool of its own but the ones that reach MCP servers, and still has the rules and the skills of the project. The only server it gets is the door of the script (ADR 0216), and the words about the script go in the system prompt of the session, because agy shows the tools of a server only by name. The person's own stdio servers of agy are functions of the script. What agy's settings refuse, the script refuses too, except rules by a regular expression.

## Options considered

Only offering the script beside its own tools: it uses its own, and nothing holds them. `excludeDefaultComponents: true`: some 15,000 tokens less, but the rules and the skills of the project are gone. Refusing its tools when it asks: it asks for none of the reads, and in some modes for nothing. An agent file given by its path: agy ignores it with no word.

## Consequences

A conversation of agy keeps the tools it began with, so one from before cannot pass to the script, nor one with it leave it. agy says nothing when the custom agent is missing: if it uses one of its own tools in a conversation by scripts, the turn is stopped and the person is told. Moe writes one file in the person's folder of agy. A message still cannot join a turn of agy that is going on. Tried with agy 1.6.7: files, shell, the rules of the project, a script of 80 seconds, and a conversation taken up again; not with a contract.

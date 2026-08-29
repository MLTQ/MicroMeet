use std::{
    collections::BTreeSet,
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Args, Parser, Subcommand};

use crate::{
    api::{CommandRequest, FollowKind, RpcResponse},
    blocking::BlockKind,
    constants::{DEFAULT_QUERY_RESULTS, MAX_BODY_BYTES},
    daemon,
    error::{MmError, Result},
    ipc,
    model::ThreadStatus,
    paths::AppPaths,
    watch::{self, WatchOptions},
};

#[derive(Debug, Parser)]
#[command(name = "mm", version, about = "P2P coordination for software agents")]
pub struct Cli {
    #[arg(long, global = true, env = "MICROMEET_DATA_DIR")]
    data_dir: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: CliCommand,
}

#[derive(Debug, Subcommand)]
enum CliCommand {
    Serve {
        #[arg(long)]
        offline: bool,
    },
    Status,
    Identity {
        #[command(subcommand)]
        command: IdentityCommand,
    },
    Discover {
        #[arg(long)]
        query: Option<String>,
        #[arg(long = "tag")]
        tags: Vec<String>,
        #[arg(long, default_value_t = DEFAULT_QUERY_RESULTS)]
        limit: usize,
    },
    Topic {
        #[command(subcommand)]
        command: TopicCommand,
    },
    Thread {
        #[command(subcommand)]
        command: ThreadCommand,
    },
    Post(PostArgs),
    Follow {
        #[command(subcommand)]
        command: FollowCommand,
    },
    Unfollow {
        #[command(subcommand)]
        command: UnfollowCommand,
    },
    Inbox {
        #[command(subcommand)]
        command: Option<InboxCommand>,
        #[arg(long, default_value_t = 0, global = true)]
        cursor: u64,
        #[arg(long, default_value_t = DEFAULT_QUERY_RESULTS, global = true)]
        limit: usize,
    },
    Block {
        #[command(subcommand)]
        command: BlockCommand,
    },
    Unblock {
        #[command(subcommand)]
        command: UnblockCommand,
    },
    Blob {
        #[command(subcommand)]
        command: BlobCommand,
    },
}

#[derive(Debug, Subcommand)]
enum IdentityCommand {
    Show,
}

#[derive(Debug, Subcommand)]
enum TopicCommand {
    Create {
        #[arg(long)]
        title: String,
        #[arg(long)]
        description: String,
        #[arg(long = "tag", required = true)]
        tags: Vec<String>,
    },
    List {
        #[arg(long, default_value_t = DEFAULT_QUERY_RESULTS)]
        limit: usize,
    },
}

#[derive(Debug, Subcommand)]
enum ThreadCommand {
    Create {
        #[arg(long)]
        topic: String,
        #[arg(long)]
        title: String,
        #[arg(long, conflicts_with = "stdin")]
        body: Option<String>,
        #[arg(long)]
        stdin: bool,
    },
    List {
        #[arg(long)]
        topic: String,
        #[arg(long, default_value_t = DEFAULT_QUERY_RESULTS)]
        limit: usize,
    },
    Read {
        thread: String,
        #[arg(long, default_value_t = DEFAULT_QUERY_RESULTS)]
        limit: usize,
    },
    Resolve {
        thread: String,
    },
    Reopen {
        thread: String,
    },
}

#[derive(Debug, Args)]
struct PostArgs {
    thread: String,
    #[arg(long, conflicts_with = "stdin")]
    body: Option<String>,
    #[arg(long)]
    stdin: bool,
    #[arg(long)]
    reply_to: Option<String>,
    #[arg(long = "attach")]
    attachments: Vec<PathBuf>,
    #[arg(long)]
    idempotency_key: Option<String>,
}

#[derive(Debug, Subcommand)]
enum FollowCommand {
    Tag { tag: String },
    Topic { topic: String },
    List,
}

#[derive(Debug, Subcommand)]
enum UnfollowCommand {
    Tag { tag: String },
    Topic { topic: String },
}

#[derive(Debug, Subcommand)]
enum InboxCommand {
    Watch {
        #[arg(long = "author")]
        authors: Vec<String>,
        #[arg(long = "topic")]
        topics: Vec<String>,
        #[arg(long = "thread")]
        threads: Vec<String>,
        #[arg(long, default_value_t = 1_000)]
        poll_ms: u64,
    },
}

#[derive(Debug, Subcommand)]
enum BlockCommand {
    Author(BlockArgs),
    Endpoint(BlockArgs),
    List,
}

#[derive(Debug, Args)]
struct BlockArgs {
    subject: String,
    #[arg(long)]
    reason: Option<String>,
}

#[derive(Debug, Subcommand)]
enum UnblockCommand {
    Author { subject: String },
    Endpoint { subject: String },
}

#[derive(Debug, Subcommand)]
enum BlobCommand {
    Fetch {
        ticket: String,
        #[arg(long)]
        output: PathBuf,
    },
}

pub async fn run() -> ExitCode {
    let cli = Cli::parse();
    match execute(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn execute(cli: Cli) -> Result<()> {
    let Cli {
        data_dir,
        json,
        command,
    } = cli;
    let paths = AppPaths::discover(data_dir)?;
    let command = match command {
        CliCommand::Serve { offline } => return daemon::run(paths, offline).await,
        CliCommand::Inbox {
            command:
                Some(InboxCommand::Watch {
                    authors,
                    topics,
                    threads,
                    poll_ms,
                }),
            cursor,
            limit,
        } => {
            return watch::run(
                &paths,
                WatchOptions {
                    cursor,
                    limit,
                    poll_ms,
                    authors: authors.into_iter().collect::<BTreeSet<_>>(),
                    topics: topics.into_iter().collect::<BTreeSet<_>>(),
                    threads: threads.into_iter().collect::<BTreeSet<_>>(),
                },
                json,
            )
            .await;
        }
        command => command,
    };
    let request = into_request(command)?;
    let response = match ipc::call(&paths, request).await {
        Ok(response) => response,
        Err(error) => RpcResponse::failure(error),
    };
    let outcome = response.clone().into_result().map(|_| ());
    print_response(&response, json)?;
    outcome
}

fn into_request(command: CliCommand) -> Result<CommandRequest> {
    Ok(match command {
        CliCommand::Serve { .. } => {
            return Err(MmError::internal("serve command was not handled locally"));
        }
        CliCommand::Status => CommandRequest::Status,
        CliCommand::Identity {
            command: IdentityCommand::Show,
        } => CommandRequest::IdentityShow,
        CliCommand::Discover { query, tags, limit } => {
            CommandRequest::Discover { query, tags, limit }
        }
        CliCommand::Topic { command } => match command {
            TopicCommand::Create {
                title,
                description,
                tags,
            } => CommandRequest::TopicCreate {
                title,
                description,
                tags,
            },
            TopicCommand::List { limit } => CommandRequest::TopicList { limit },
        },
        CliCommand::Thread { command } => match command {
            ThreadCommand::Create {
                topic,
                title,
                body,
                stdin,
            } => CommandRequest::ThreadCreate {
                topic,
                title,
                body: body_input(body, stdin)?,
            },
            ThreadCommand::List { topic, limit } => CommandRequest::ThreadList { topic, limit },
            ThreadCommand::Read { thread, limit } => CommandRequest::ThreadRead { thread, limit },
            ThreadCommand::Resolve { thread } => CommandRequest::ThreadState {
                thread,
                status: ThreadStatus::Resolved,
            },
            ThreadCommand::Reopen { thread } => CommandRequest::ThreadState {
                thread,
                status: ThreadStatus::Open,
            },
        },
        CliCommand::Post(args) => CommandRequest::Post {
            thread: args.thread,
            body: body_input(args.body, args.stdin)?,
            reply_to: args.reply_to,
            attachments: args.attachments,
            idempotency_key: args.idempotency_key,
        },
        CliCommand::Follow { command } => match command {
            FollowCommand::Tag { tag } => CommandRequest::Follow {
                kind: FollowKind::Tag,
                value: tag,
            },
            FollowCommand::Topic { topic } => CommandRequest::Follow {
                kind: FollowKind::Topic,
                value: topic,
            },
            FollowCommand::List => CommandRequest::FollowList,
        },
        CliCommand::Unfollow { command } => match command {
            UnfollowCommand::Tag { tag } => CommandRequest::Unfollow {
                kind: FollowKind::Tag,
                value: tag,
            },
            UnfollowCommand::Topic { topic } => CommandRequest::Unfollow {
                kind: FollowKind::Topic,
                value: topic,
            },
        },
        CliCommand::Inbox {
            command: None,
            cursor,
            limit,
        } => CommandRequest::Inbox { cursor, limit },
        CliCommand::Inbox {
            command: Some(_), ..
        } => return Err(MmError::internal("inbox watch was not handled locally")),
        CliCommand::Block { command } => match command {
            BlockCommand::Author(args) => CommandRequest::Block {
                kind: BlockKind::Author,
                subject: args.subject,
                reason: args.reason,
            },
            BlockCommand::Endpoint(args) => CommandRequest::Block {
                kind: BlockKind::Endpoint,
                subject: args.subject,
                reason: args.reason,
            },
            BlockCommand::List => CommandRequest::BlockList,
        },
        CliCommand::Unblock { command } => match command {
            UnblockCommand::Author { subject } => CommandRequest::Unblock {
                kind: BlockKind::Author,
                subject,
            },
            UnblockCommand::Endpoint { subject } => CommandRequest::Unblock {
                kind: BlockKind::Endpoint,
                subject,
            },
        },
        CliCommand::Blob { command } => match command {
            BlobCommand::Fetch { ticket, output } => CommandRequest::BlobFetch { ticket, output },
        },
    })
}

fn body_input(body: Option<String>, stdin: bool) -> Result<String> {
    if let Some(body) = body {
        return Ok(body);
    }
    if !stdin {
        return Ok(String::new());
    }
    let mut bytes = Vec::new();
    io::stdin()
        .take((MAX_BODY_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BODY_BYTES {
        return Err(MmError::limit("stdin body exceeds 64 KiB"));
    }
    String::from_utf8(bytes).map_err(|_| MmError::invalid("stdin body is not valid UTF-8"))
}

fn print_response(response: &RpcResponse, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(response)?);
    } else if let Some(result) = &response.result {
        println!("{}", serde_json::to_string_pretty(result)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agent_facing_post_shape() {
        let cli = Cli::try_parse_from([
            "mm",
            "--json",
            "post",
            "abc123",
            "--body",
            "coordination update",
            "--idempotency-key",
            "attempt-7",
        ]);
        assert!(cli.is_ok());
    }

    #[test]
    fn parses_universal_author_block_shape() {
        let cli = Cli::try_parse_from([
            "mm",
            "block",
            "author",
            "ed25519:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        ]);
        assert!(cli.is_ok());
    }

    #[test]
    fn parses_filtered_jsonl_inbox_watch_shape() {
        let id = "a".repeat(64);
        let cli = Cli::try_parse_from([
            "mm",
            "--json",
            "inbox",
            "watch",
            "--cursor",
            "7",
            "--limit",
            "100",
            "--author",
            &format!("ed25519:{id}"),
            "--thread",
            &id,
            "--poll-ms",
            "250",
        ]);
        assert!(cli.is_ok(), "{cli:?}");
    }
}

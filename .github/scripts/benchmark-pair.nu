#!/usr/bin/env nu

# Run fresh base and PR benchmarks serially on one GitHub Actions runner.
# Invoke from the root checkout:
#   nu .github/scripts/benchmark-pair.nu revisions
#   nu .github/scripts/benchmark-pair.nu run
#
# `revisions` reads GITHUB_EVENT_NAME and GITHUB_EVENT_PATH. Manual dispatch
# also uses GITHUB_REPOSITORY, PR_NUMBER, and GH_TOKEN to fetch the PR with gh.
# It writes checkout outputs to GITHUB_OUTPUT and saves revisions.json plus
# pr-info/PR_NUMBER under BENCHMARK_RESULTS for execution and comment posting.
#
# `run` expects those revisions and a PR checkout at
# GITHUB_WORKSPACE/benchmark-workspace at the PR's merge revision. Fetch the
# base commit with checkout's configured Git credentials, then benchmark both
# revisions in this one checkout. GITHUB_SERVER_URL supplies the Git host.
# Switch revisions after the base build so Git updates changed files and
# Cargo reuses unchanged artifacts in the checkout's normal target/ directory.
# Keep that directory intact when switching revisions.
# Start and finish on the merge revision for rust-cache's dependency key and cleanup.
# The workflow selects Rust and supplies absolute BENCHMARK_RESULTS and
# CRITERION_HOME paths. Measurements are fresh and stay outside the build cache.
# git, cargo, rustc, lscpu, cargo-bloat, and strip must be available. Run the
# report script afterward to compare the saved baselines. cargo-bloat measures
# the unstripped executable, whose debug info comes from the precompiled std on
# Linux, so save the debug-stripped size as well for the report.

# Resolve exact commit SHAs and their repositories for automatic or manual runs.
# Write base_sha, base_repository, and pr_sha to GITHUB_OUTPUT.
# Save revisions.json and pr-info/PR_NUMBER beneath BENCHMARK_RESULTS.
def 'main revisions' [] {
    let event = open $env.GITHUB_EVENT_PATH
    let manual = $env.GITHUB_EVENT_NAME == workflow_dispatch
    let pr = if $manual {
        ^gh api $"repos/($env.GITHUB_REPOSITORY)/pulls/($env.PR_NUMBER)" | from json
    } else { $event.pull_request }
    let pr_sha = if $manual { $pr.merge_commit_sha } else { $env.GITHUB_SHA }
    # An unmergeable PR has no proposed merge; stop instead of the fork head.
    if $pr_sha == null {
        error make {msg: "GitHub has no merge revision for this PR."}
    }
    let base_sha = if $manual {
        ^gh api $"repos/($pr.base.repo.full_name)/git/commits/($pr_sha)" --jq '.parents[0].sha' | str trim
    } else { $pr.base.sha }
    let revisions = {
        base_sha: $base_sha, base_repository: $pr.base.repo.full_name,
        pr_sha: $pr_sha
    }
    mkdir ($env.BENCHMARK_RESULTS | path join pr-info)
    $pr.number | into string | save --raw -f ($env.BENCHMARK_RESULTS | path join pr-info/PR_NUMBER)
    $revisions | save -f ($env.BENCHMARK_RESULTS | path join revisions.json)
    $revisions | transpose key value | each {|item| $"($item.key)=($item.value)\n" }
        | str join | save --append $env.GITHUB_OUTPUT
}

# Buffer a command's stdout/stderr, save both verbatim, print them, and return
# its exit code. A process failure remains data so the other arm can still run.
def capture [
    command: closure # The external command to run.
    output: path # Stdout file; stderr is saved alongside it with a .stderr suffix.
] {
    let result = do $command | complete
    $result.stdout | save --raw -f $output
    $result.stderr | save --raw -f $"($output).stderr"
    print -n $result.stdout
    print -e -n $result.stderr
    $result.exit_code
}

# Run base bench/bloat, then PR bench/bloat with the workflow-selected compiler.
# Save compiler/CPU information and per-arm logs. Attempt both arms before
# failing with the collected command statuses and Criterion errors.
# Skip an arm if its revision cannot be checked out, but attempt the other arm.
def 'main run' [] {
    let revisions = open ($env.BENCHMARK_RESULTS | path join revisions.json)
    ^rustc -vV | save --raw -f ($env.BENCHMARK_RESULTS | path join environment.txt)
    ^lscpu | save --raw --append ($env.BENCHMARK_RESULTS | path join environment.txt)
    print (open --raw ($env.BENCHMARK_RESULTS | path join environment.txt))
    mkdir $env.CRITERION_HOME
    cd ($env.GITHUB_WORKSPACE | path join benchmark-workspace)
    mut failures = []
    for arm in [{name: base, sha: $revisions.base_sha} {name: pr, sha: $revisions.pr_sha}] {
        let results = $env.BENCHMARK_RESULTS | path join $arm.name
        mkdir ($results | path join bloat)
        print $"Benchmarking ($arm.name) at ($arm.sha)"
        if $arm.name == base {
            let fetch = $results | path join fetch.txt
            let repository = $"($env.GITHUB_SERVER_URL)/($revisions.base_repository).git"
            let status = capture { ^git fetch --no-tags --depth 1 $repository $arm.sha } $fetch
            if $status != 0 {
                $failures = $failures | append $"($arm.name) at ($arm.sha): git fetch exited ($status)
Logs: ($fetch), ($fetch).stderr"
                continue
            }
        }
        let checkout = $results | path join checkout.txt
        let status = capture { ^git checkout --detach $arm.sha } $checkout
        if $status != 0 {
            $failures = $failures | append $"($arm.name) at ($arm.sha): git checkout exited ($status)
Logs: ($checkout), ($checkout).stderr"
            continue
        }
        let log = $results | path join output.txt
        let status = capture {
            # Exclude the synthetic `wrap_stress` scaling target from automated runs.
            ^cargo bench --locked -p typstyle-core --bench pretty_print --bench typst_docs -- --save-baseline $arm.name
        } $log
        # Criterion can report failed cases on stdout while returning success.
        let errors = open --raw $log | lines | where {|line| $line | str contains 'Criterion.rs ERROR:' }
        if $status != 0 or not ($errors | is-empty) {
            $failures = $failures | append $"($arm.name) at ($arm.sha): cargo bench exited ($status)
($errors | str join (char newline))
Logs: ($log), ($log).stderr"
        }
        let bloat = $results | path join bloat $"bloat-($arm.name).json"
        print $"Measuring ($arm.name) binary size at ($arm.sha)"
        let status = capture {
            # cargo-bloat builds the release executable itself.
            ^cargo bloat --locked --release --crates --bin typstyle --message-format json
        } $bloat
        if $status != 0 {
            $failures = $failures | append $"($arm.name) at ($arm.sha): cargo bloat exited ($status)
Logs: ($bloat), ($bloat).stderr"
        } else {
            # cargo-bloat reports the unstripped executable, which on Linux
            # carries megabytes of debug info from the precompiled std. Strip
            # a copy as the shipped artifacts do and record that size.
            let stripped = $results | path join bloat "typstyle-stripped"
            cp "target/release/typstyle" $stripped
            let strip_log = $results | path join bloat $"strip-($arm.name).txt"
            let status = capture { ^strip --strip-debug $stripped } $strip_log
            if $status == 0 {
                { "file-size": (ls $stripped | get 0.size) }
                    | save -f ($results | path join bloat $"size-($arm.name).json")
            } else {
                $failures = $failures | append $"($arm.name) at ($arm.sha): strip exited ($status)
Logs: ($strip_log), ($strip_log).stderr"
            }
            rm -f $stripped
        }
    }
    if not ($failures | is-empty) {
        error make {msg: $"Benchmark failures:\n($failures | str join (char newline))"}
    }
}

# Resolve PR revisions, then run both benchmark arms; see the subcommand help.
def main [] { help main }

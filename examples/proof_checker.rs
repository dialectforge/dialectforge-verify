// DialectForge Verify — Complete Integration Example
// Run: DFVERIFY_KEY=your-key cargo run --example proof_checker
//
// This demonstrates the full workflow:
// 1. Health check + initialize a context
// 2. Register proof checker modules (including an observer)
// 3. Verify cross-module calls, showing typed DFVError variants
// 4. Register theorems with lineage
// 5. Revoke a buggy module
// 6. See surgical scarring in action

use dialectforge_verify::{DFVError, DFVerifyClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api_key = std::env::var("DFVERIFY_KEY").unwrap_or_else(|_| "YOUR-API-KEY-HERE".to_string());

    // Points at https://verify.dialectforge.com by default.
    // For on-prem/staging: .with_base_url("https://verify.internal.example.com")
    let mut client = DFVerifyClient::new(&api_key);

    // Step 0: Health check (no auth required).
    let health = client.health().await?;
    println!(
        "Server: {} {} ({})\n",
        health.service, health.version, health.status
    );

    // Step 1: Initialize. context_id is derived from the API key and stable
    // across both client and server restarts.
    println!("Initializing DialectForge Verify...");
    let init = client.init().await?;
    println!("  Context id:          {}", init.context_id);
    println!("  Master seed prefix:  {}", init.master_seed_prefix);
    println!("  Reloaded from disk:  {}\n", init.reloaded);

    // Step 2: Register modules.
    println!("Registering proof checker modules...");
    let eq = client.register_module("equality").await?;
    println!("  equality    -> seed: {}", eq);
    let tc = client.register_module("typechecker").await?;
    println!("  typechecker -> seed: {}", tc);
    let cc = client.register_module("consistency").await?;
    println!("  consistency -> seed: {}", cc);

    // Observer: an LLM or unverified fallback. Can read, cannot write.
    let llm = client.register_observer("llm_tactic").await?;
    println!("  llm_tactic  -> seed: {} (observer)\n", llm);

    // Step 3: Verify cross-module calls. Typed DFVError lets us distinguish
    // isolation violations from transport errors.
    println!("Testing cross-module isolation...");

    match client
        .check("typechecker", "equality", /* is_write = */ false)
        .await
    {
        Ok(()) => println!("  OK  typechecker -> equality (read):  ALLOWED"),
        Err(e) => println!("  ERR typechecker -> equality (read):  {}", e),
    }

    match client
        .check("equality", "typechecker", /* is_write = */ true)
        .await
    {
        Ok(()) => println!("  !!  equality -> typechecker (write): ALLOWED (should not happen)"),
        Err(DFVError::DialectFault(msg)) => {
            println!("  OK  equality -> typechecker (write): blocked ({})", msg)
        }
        Err(e) => println!("  ERR unexpected: {}", e),
    }

    match client
        .check("llm_tactic", "equality", /* is_write = */ true)
        .await
    {
        Ok(()) => println!("  !!  llm_tactic -> equality (write):  ALLOWED (should not happen)"),
        Err(DFVError::TerminalFault(msg)) => println!(
            "  OK  llm_tactic -> equality (write):  terminal fault ({})",
            msg
        ),
        Err(e) => println!("  ERR unexpected: {}", e),
    }
    println!();

    // Step 4: Register verified theorems.
    println!("Registering verified theorems...");
    client
        .register_theorem("t1", "Nat.add_comm", "equality", vec![])
        .await?;
    client
        .register_theorem("t2", "List.sort_len", "equality", vec![])
        .await?;
    client
        .register_theorem("t3", "Vec.map_id", "typechecker", vec![])
        .await?;
    client
        .register_theorem("t4", "Tree.balance", "consistency", vec![])
        .await?;
    // t5 depends on t2 (which is verified by equality)
    client
        .register_theorem("t5", "Sort.correct", "typechecker", vec!["t2".into()])
        .await?;
    println!("  5 theorems registered\n");

    // Step 5: Bug found! Revoke equality checker.
    println!("BUG FOUND in equality checker!");
    println!("Without Verify: ALL 5 theorems suspect, full re-audit needed.");
    println!("With Verify:\n");

    let report = client
        .revoke("equality", "Soundness bug in eq comparison")
        .await?;
    println!("  Directly scarred:     {}", report.directly_scarred);
    println!("  Transitively scarred: {}", report.transitively_scarred);
    println!("  Preserved:            {}", report.preserved);
    println!("  Total theorems:       {}", report.total_theorems);
    println!("\n  Full re-audits needed: 0");

    // Step 6: Confirm via /status.
    let (verified, scarred, transitively_scarred) = client.status().await?;
    println!(
        "\nFinal counts -> verified: {}, scarred: {}, transitively scarred: {}",
        verified, scarred, transitively_scarred
    );

    Ok(())
}

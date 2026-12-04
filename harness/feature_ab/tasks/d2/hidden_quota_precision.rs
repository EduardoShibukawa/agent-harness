use hkit_core::parse_orca_account_list_json;

#[test]
fn fractional_provider_usage_must_not_round_below_actual_usage() -> Result<(), String> {
    let raw = r#"{"result":{"rateLimits":{"demo":{"provider":"demo","status":"ok","session":{"usedPercent":90.1},"weekly":{"usedPercent":90.01}}}}}"#;
    let snapshot = parse_orca_account_list_json(raw, 7, "hidden")?;
    let provider = &snapshot.providers[0];
    assert_eq!(provider.session_used_pct, Some(91));
    assert_eq!(provider.weekly_used_pct, Some(91));
    assert_eq!(provider.used_pct, 91);
    Ok(())
}

#[test]
fn bucket_display_percentages_keep_nearest_integer_rule() -> Result<(), String> {
    let raw = r#"{"result":{"rateLimits":{"demo":{"provider":"demo","status":"ok","session":{"usedPercent":90.1},"buckets":[{"name":"b","group":"b","usedPercent":90.4}]}}}}"#;
    let snapshot = parse_orca_account_list_json(raw, 7, "hidden")?;
    let provider = &snapshot.providers[0];
    assert_eq!(provider.session_used_pct, Some(91)); // provider ceiling
    assert_eq!(provider.buckets[0].used_pct, 90); // bucket nearest
    Ok(())
}

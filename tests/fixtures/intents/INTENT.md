# The owner's initial requests

> Test fixture for the SPEC judge: one request per fixture SPEC, by its `intent` id.

- **AH-I900:** Give `hkit doctor` a `--json` flag that prints the result in the shape
  `schemas/doctor_report.schema.json` already defines, so scripts do not parse its human text.
- **AH-I901:** Scripts read the result of `hkit doctor` without parsing its human text.
- **AH-I902:** Make the nightly test run faster.
- **AH-I903:** Stop unreviewed changes from reaching `main`.
- **AH-I904:** Keep the judge working when the nightly job is removed.
- **AH-I905:** Bench runs should not wait for a server start.
- **AH-I906:** Find slow runs without opening each log.
- **AH-I907:** `hkit doctor` should finish in under one second.
- **AH-I908:** The doctor code should be easier to change.

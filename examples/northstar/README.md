# Northstar Service Desk

Northstar is a fictional company that sells a subscription analytics service. Its first-line team handles employee requests and customer escalations in one Jira project, NS. Agents check the proposed destination before handing off a ticket. All records, dates and identifiers are synthetic.

| Team | Routes | Scope |
|---|---|---|
| Workplace | W1–W4 | Staff sign-in, remote network, shared folders and badges |
| Finance | F1–F4 | Invoices, refunds, plan changes and declined payments |
| Engineering | E1–E4 | Builds, reporting, editor and product search |
| Customer Success | C1–C4 | Customer workspace ownership, invitations, roles and setup |
| Integrations | I1–I4 | External databases, CRM authorization, file parsing and mapping |
| Messaging | M1–M4 | Delivery, digest schedules, preferences and alert thresholds |
| Site Reliability | S1–S4 | Outages, latency, worker queues and site certificates |
| Security | X1–X4 | Suspicious emails, disclosures, endpoint alerts and unexpected activity |
| Data Platform | D1–D4 | Internal replication, capacity, backups and transaction locks |
| People Operations | H1–H4 | Leave, employment letters, employee onboarding and reporting lines |

Use the requested outcome to break ties. An invoice mentioning a refund can still belong to Ledger. A failed build of the dashboard belongs to Forge. Send unrelated requests, tickets with too little detail and tickets containing two independent problems to human review.

## Files and evaluation

1. Read the [offline profile](profile.json) and [route catalog](routes.json). Field IDs and the search limit are illustrative. This fixture has no credentials or write permissions. It is a draft for the importer, not a deployed Jira configuration.
2. Read [issues](issues.json) in chronological order. Only summary and description are model inputs. Join [targets](targets.json) by ID outside the feature pipeline. A null route means human review. Keep the challenge set out of fitting and tuning.
3. Each chronological split (train, validation, test) contains 52 tickets. The original six routes have three scenarios each and the other 34 have one each. Every scenario occurs in different languages across splits. The [relevance file](relevance.json) maps all 104 validation and test tickets to one earlier training example each. Search the training split only. Other results are unjudged. Use timestamps for ordering because original IDs were preserved during expansion.
4. The 18 challenge tickets include nine with a destination and nine requiring review. Count wrong destinations, missed review cases and unnecessary referrals separately.

The 174 tickets include 58 each in Russian, English and mixed language. Most routes have just one training example. Use this fixture for cross-language retrieval and routing checks. It cannot establish accuracy on unseen scenarios or production data. Each route has a single system, so independent multi-label system prediction requires a separate dataset.

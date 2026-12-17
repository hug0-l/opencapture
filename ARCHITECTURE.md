# OpenCapture architecture (draft)

- Services per role: source manager, live job engine, SNMP agent. Workflow document = own JSON.
- Trigger engine states: Waiting / Queued / Recording / Pending / Complete / Failed.
- Outputs: primary/secondary/tertiary templates; Mimir = highres.NNNNNN.ts + webproxy.NNNNNN.ts
  (same index) + live.NNNNN.jpg 320x180 @1/s; Push = Open mode S3 realtime; Deploy = Closed mode.
- SNMP OIDs exactly per evidence/capture-snmp-mib-objects.tsv (hotfix: header comment stale; ASN.1 wins).

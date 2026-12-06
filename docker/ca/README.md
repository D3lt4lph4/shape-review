# Extra certificate authorities

Put here, as PEM files ending in `.crt`, any root certificate the containers must trust and do not
know: typically the one of an antivirus or a company proxy that inspects HTTPS on this computer.
Without it, building the image fails on the first download with a certificate error.

The files are copied into the image when it is built and are kept out of git. On Windows, export
the certificate from "Manage computer certificates", Trusted Root Certification Authorities, as
Base-64 encoded X.509.

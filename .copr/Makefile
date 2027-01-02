.PHONY: srpm
srpm:
	dnf -y install cargo git-core rpm-build python3 tar gzip /usr/bin/curl
	bash .copr/srpm.sh "$(outdir)"

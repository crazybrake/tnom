.PHONY: help ios-build ios-sign ios-install

help:
	@printf '%s\n' 'ios-build: build and sign the iPhone app' \
	  'ios-sign: sign an existing Rust device build' \
	  'ios-install: install the signed app without build or launch'

ios-build:
	caffeinate -i bash apps/ios/build.sh device
	caffeinate -i bash apps/ios/install.sh --prepare-only

ios-sign:
	caffeinate -i bash apps/ios/install.sh --prepare-only

ios-install:
	caffeinate -i bash apps/ios/install.sh --install-only

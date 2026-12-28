SHELL := /bin/bash

.PHONY: test harness check floor iso usb release clean

test:
	cd tx && cargo test

harness:
	cd tx && cargo run --quiet --bin harness

check:
	./check-os.sh

floor:
	./build-floor.sh

iso:
	./build-iso.sh

usb:
	./build-usb.sh

release:
	./release.sh "$(VERSION)" --build

clean:
	rm -rf tx/target dist

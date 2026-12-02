# Both RTL test corpora (each described by its own Makefile, rules in rules.mk).
SUBDIRS := corpus bench
.PHONY: build check clean
build check clean:
	@for d in $(SUBDIRS); do $(MAKE) -C $$d $@ || exit 1; done

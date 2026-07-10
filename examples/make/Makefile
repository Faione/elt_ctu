CC ?= cc
AR ?= ar
ELF_CTU_TOOL ?= ../../target/debug/elf-ctu
REAL_CC ?= $(CC)

COMMON := ../common
BUILD := build
CAPTURE := $(BUILD)/capture
WRAPPED_CC := $(ELF_CTU_TOOL) compiler-wrapper --real-compiler $(REAL_CC) --capture-root $(CAPTURE) --
CFLAGS := -g -std=c11 -Wall -Wextra -I$(COMMON)/include

.PHONY: all clean bundle verify

all: $(BUILD)/make_demo

$(BUILD)/make_demo: $(BUILD)/main.o $(BUILD)/libdemo_core.a
	$(WRAPPED_CC) $(BUILD)/main.o $(BUILD)/libdemo_core.a -o $@

$(BUILD)/libdemo_core.a: $(BUILD)/used.o $(BUILD)/unused.o
	$(AR) rcs $@ $^

$(BUILD)/main.o: $(COMMON)/src/main.c | $(BUILD)
	$(WRAPPED_CC) $(CFLAGS) -c $< -o $@

$(BUILD)/used.o: $(COMMON)/src/used.c | $(BUILD)
	$(WRAPPED_CC) $(CFLAGS) -c $< -o $@

$(BUILD)/unused.o: $(COMMON)/src/unused.c | $(BUILD)
	$(WRAPPED_CC) $(CFLAGS) -c $< -o $@

$(BUILD):
	mkdir -p $@

bundle: all
	$(ELF_CTU_TOOL) bundle \
	  --artifact $(BUILD)/make_demo \
	  --capture-root $(CAPTURE) \
	  --output $(BUILD)/ctu-bundle \
	  --skip-extdef

verify: bundle
	grep -q 'main.c' $(BUILD)/ctu-bundle/manifest.json
	grep -q 'used.c' $(BUILD)/ctu-bundle/manifest.json
	! grep -q 'unused.c' $(BUILD)/ctu-bundle/manifest.json

clean:
	rm -rf $(BUILD)


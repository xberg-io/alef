#include <stdlib.h>
#include <string.h>

#include "lib.h"

static char stored[4096];

demoHandle demo_point_from_json(const char *json) {
	size_t length = strlen(json);
	if (length < 2 || json[length - 1] != '}' || length >= sizeof(stored)) {
		return 0;
	}
	memcpy(stored, json, length + 1);
	return 1;
}

char *demo_point_to_json(demoHandle handle) {
	(void)handle;
	#ifdef DEMO_DROPS_A_FIELD
	return strdup("{\"label\":\"alef-Label-0\"}");
	#else
	return strdup(stored);
	#endif
}

void demo_point_free(demoHandle handle) { (void)handle; }
void demo_free_string(char *value) { free(value); }

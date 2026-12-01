import json
import sys


def respond(request):
    return request


if __name__ == "__main__":
    print("CAAC_OBSERVATION " + json.dumps(respond(sys.argv[1])))
